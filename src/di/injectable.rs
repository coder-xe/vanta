use crate::{
    di::{
        container::VantaContainer,
        instance_wrapper::{InstanceWrapper, LifecycleCallbacks},
        module::{Module, ModuleToken},
        scope::{ContextId, STATIC_CONTEXT, Scope},
    },
    error::CoreError,
    lifecycle::BoxFuture,
};
use std::{
    any::{Any, TypeId, type_name},
    collections::HashSet,
    marker::PhantomData,
    sync::Arc,
};
use tokio::sync::OnceCell;

/// Contract for DI-managed providers and controllers.
/// Can be implemented manually or derived via `#[derive(Injectable)]`.
pub trait Injectable: Send + Sync + 'static {
    fn scope() -> Scope {
        Scope::Default
    }

    fn lifecycle() -> LifecycleCallbacks {
        LifecycleCallbacks::default()
    }

    fn inject(
        module_ref: ModuleRef,
        context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>>
    where
        Self: Sized;
}

/// Resolves dependencies across modules, enforcing module encapsulation and scopes.
#[derive(Default)]
pub struct Injector;

impl Injector {
    pub fn new() -> Self {
        Self
    }

    /// Loads and caches a singleton provider or controller in its `InstanceWrapper`.
    pub async fn load_instance(
        self: &Arc<Self>,
        wrapper: &Arc<InstanceWrapper>,
        module: &Arc<Module>,
        container: &Arc<VantaContainer>,
    ) -> Result<(), CoreError> {
        if !wrapper.is_dependency_tree_static() || wrapper.get_static_instance().is_some() {
            return Ok(());
        }

        let module_ref = ModuleRef::new(container.clone(), module.clone(), self.clone());
        let instance = self
            .resolve_wrapper(wrapper, &module_ref, STATIC_CONTEXT)
            .await?;
        wrapper.set_static_instance(instance);
        Ok(())
    }

    pub async fn resolve_wrapper(
        self: &Arc<Self>,
        wrapper: &Arc<InstanceWrapper>,
        module_ref: &ModuleRef,
        context_id: ContextId,
    ) -> Result<Arc<dyn Any + Send + Sync>, CoreError> {
        match wrapper.scope {
            Scope::Default => {
                if let Some(existing) = wrapper.get_static_instance() {
                    return Ok(existing);
                }
                let next_ref = module_ref.push_resolving(wrapper.type_id, wrapper.name)?;
                let created = (wrapper.factory)(next_ref, STATIC_CONTEXT).await?;
                wrapper.set_static_instance(created.clone());
                Ok(created)
            }
            Scope::Request => {
                if context_id.is_static() {
                    return Err(CoreError::ScopeMismatch(format!(
                        "Cannot get request-scoped provider '{}' without an active request ContextId; use resolve() instead.",
                        wrapper.name
                    )));
                }
                if let Some(existing) = wrapper.get_request_instance(context_id) {
                    return Ok(existing);
                }
                let next_ref = module_ref.push_resolving(wrapper.type_id, wrapper.name)?;
                let created = (wrapper.factory)(next_ref, context_id).await?;
                wrapper.set_request_instance(context_id, created.clone());
                Ok(created)
            }
            Scope::Transient => {
                let next_ref = module_ref.push_resolving(wrapper.type_id, wrapper.name)?;
                (wrapper.factory)(next_ref, context_id).await
            }
        }
    }

    /// Finds a provider wrapper visible from `host_module` (local providers -> exported imports -> global modules).
    pub fn lookup_provider(
        &self,
        container: &VantaContainer,
        host_module: &Arc<Module>,
        target_id: &TypeId,
    ) -> Option<(Arc<Module>, Arc<InstanceWrapper>)> {
        if let Some(local) = host_module.get_provider(target_id) {
            return Some((host_module.clone(), local));
        }

        let mut visited = HashSet::new();
        visited.insert(host_module.token.clone());
        for import_tok in host_module.imports() {
            if let Some(found) =
                self.lookup_in_imported_module(container, &import_tok, target_id, &mut visited)
            {
                return Some(found);
            }
        }
        None
    }

    fn lookup_in_imported_module(
        &self,
        container: &VantaContainer,
        module_tok: &ModuleToken,
        target_id: &TypeId,
        visited: &mut HashSet<ModuleToken>,
    ) -> Option<(Arc<Module>, Arc<InstanceWrapper>)> {
        if !visited.insert(module_tok.clone()) {
            return None;
        }
        let module = container.get_module(module_tok)?;
        if module.exports_provider(target_id) {
            if let Some(wrapper) = module.get_provider(target_id) {
                return Some((module, wrapper));
            }
            // Provider was re-exported from one of this module's imports.
            for sub_import in module.imports() {
                if let Some(found) =
                    self.lookup_in_imported_module(container, &sub_import, target_id, visited)
                {
                    return Some(found);
                }
            }
        }

        // Re-exported modules propagate all of their exports.
        for re_exported_mod in module.exported_modules() {
            if let Some(found) =
                self.lookup_in_imported_module(container, &re_exported_mod, target_id, visited)
            {
                return Some(found);
            }
        }
        None
    }
}

/// Module-scoped DI lookup handle passed to provider factories, controllers, and `VantaApplicationContext`.
#[derive(Clone)]
pub struct ModuleRef {
    container: Arc<VantaContainer>,
    module: Arc<Module>,
    injector: Arc<Injector>,
    resolution_stack: Vec<(TypeId, &'static str)>,
}

impl ModuleRef {
    pub fn new(
        container: Arc<VantaContainer>,
        module: Arc<Module>,
        injector: Arc<Injector>,
    ) -> Self {
        Self {
            container,
            module,
            injector,
            resolution_stack: Vec::new(),
        }
    }

    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    pub fn container(&self) -> &Arc<VantaContainer> {
        &self.container
    }

    fn push_resolving(&self, type_id: TypeId, name: &'static str) -> Result<Self, CoreError> {
        if self.resolution_stack.iter().any(|(id, _)| *id == type_id) {
            let mut chain: Vec<&str> = self.resolution_stack.iter().map(|(_, n)| *n).collect();
            chain.push(name);
            return Err(CoreError::CircularDependency {
                chain: chain.join(" -> "),
            });
        }
        let mut next = self.clone();
        next.resolution_stack.push((type_id, name));
        Ok(next)
    }

    /// Retrieves a singleton provider or controller visible to this module.
    pub async fn get<T: Send + Sync + 'static>(&self) -> Result<Arc<T>, CoreError> {
        self.resolve_internal::<T>(STATIC_CONTEXT).await
    }

    /// Resolves a singleton, request-scoped, or transient provider for `context_id`.
    pub async fn resolve<T: Send + Sync + 'static>(
        &self,
        context_id: ContextId,
    ) -> Result<Arc<T>, CoreError> {
        self.resolve_internal::<T>(context_id).await
    }

    async fn resolve_internal<T: Send + Sync + 'static>(
        &self,
        context_id: ContextId,
    ) -> Result<Arc<T>, CoreError> {
        let target_id = TypeId::of::<T>();
        let dep_name = type_name::<T>();

        let (owner_module, wrapper) = self
            .injector
            .lookup_provider(&self.container, &self.module, &target_id)
            .or_else(|| {
                self.module
                    .get_controller(&target_id)
                    .map(|ctrl| (self.module.clone(), ctrl))
            })
            .ok_or_else(|| {
                let requester = self
                    .resolution_stack
                    .last()
                    .map(|(_, n)| *n)
                    .unwrap_or(self.module.name);
                CoreError::UnknownDependencies {
                    module_name: self.module.name.to_string(),
                    provider_name: requester.to_string(),
                    dependency_name: dep_name.to_string(),
                }
            })?;

        let owner_ref = ModuleRef {
            container: self.container.clone(),
            module: owner_module,
            injector: self.injector.clone(),
            resolution_stack: self.resolution_stack.clone(),
        };

        let any_inst = self
            .injector
            .resolve_wrapper(&wrapper, &owner_ref, context_id)
            .await?;

        any_inst.downcast::<T>().map_err(|_| {
            CoreError::BootstrapFailed(format!(
                "Type mismatch downcasting resolved dependency '{dep_name}'"
            ))
        })
    }

    pub(crate) fn without_stack(&self) -> Self {
        Self {
            container: self.container.clone(),
            module: self.module.clone(),
            injector: self.injector.clone(),
            resolution_stack: Vec::new(),
        }
    }
}

/// Deferred (`forwardRef`) dependency handle resolved on first access rather than during construction.
/// Breaks circular constructor dependencies between providers or modules.
pub struct Lazy<T: Send + Sync + 'static> {
    module_ref: ModuleRef,
    context_id: ContextId,
    cell: OnceCell<Arc<T>>,
    _marker: PhantomData<T>,
}

impl<T: Send + Sync + 'static> Lazy<T> {
    pub fn new(module_ref: ModuleRef, context_id: ContextId) -> Self {
        Self {
            module_ref: module_ref.without_stack(),
            context_id,
            cell: OnceCell::new(),
            _marker: PhantomData,
        }
    }

    pub async fn get(&self) -> Result<&Arc<T>, CoreError> {
        self.cell
            .get_or_try_init(|| self.module_ref.resolve::<T>(self.context_id))
            .await
    }
}
