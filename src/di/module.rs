use crate::{
    di::instance_wrapper::InstanceWrapper, pipeline::middleware::MiddlewareConfig,
    router::controller::ControllerRegistration,
};
use std::{
    any::TypeId,
    collections::{HashMap, HashSet},
    sync::{
        Arc, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Unique token identifying a static or dynamic module in `VantaContainer`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModuleToken {
    pub type_id: TypeId,
    pub tag: Option<String>,
}

impl ModuleToken {
    pub fn of<M: 'static>() -> Self {
        Self {
            type_id: TypeId::of::<M>(),
            tag: None,
        }
    }

    pub fn dynamic<M: 'static>(tag: impl Into<String>) -> Self {
        Self {
            type_id: TypeId::of::<M>(),
            tag: Some(tag.into()),
        }
    }
}

/// Runtime module container storing providers, controllers, exports, imports, and middleware.
pub struct Module {
    pub token: ModuleToken,
    pub name: &'static str,
    pub is_global: bool,
    distance: AtomicUsize,
    imports: RwLock<Vec<ModuleToken>>,
    providers: RwLock<HashMap<TypeId, Arc<InstanceWrapper>>>,
    provider_order: RwLock<Vec<TypeId>>,
    exports: RwLock<HashSet<TypeId>>,
    exported_modules: RwLock<Vec<ModuleToken>>,
    controllers: RwLock<HashMap<TypeId, Arc<InstanceWrapper>>>,
    controller_registrations: RwLock<Vec<ControllerRegistration>>,
    middlewares: RwLock<Vec<MiddlewareConfig>>,
}

impl Module {
    pub fn new(token: ModuleToken, name: &'static str, is_global: bool) -> Self {
        let distance = if is_global { usize::MAX } else { 0 };
        Self {
            token,
            name,
            is_global,
            distance: AtomicUsize::new(distance),
            imports: RwLock::new(Vec::new()),
            providers: RwLock::new(HashMap::new()),
            provider_order: RwLock::new(Vec::new()),
            exports: RwLock::new(HashSet::new()),
            exported_modules: RwLock::new(Vec::new()),
            controllers: RwLock::new(HashMap::new()),
            controller_registrations: RwLock::new(Vec::new()),
            middlewares: RwLock::new(Vec::new()),
        }
    }

    pub fn distance(&self) -> usize {
        self.distance.load(Ordering::Relaxed)
    }

    pub fn set_distance(&self, distance: usize) {
        if !self.is_global {
            self.distance.store(distance, Ordering::Relaxed);
        }
    }

    pub fn add_import(&self, token: ModuleToken) {
        let mut imports = self.imports.write().unwrap();
        if !imports.contains(&token) {
            imports.push(token);
        }
    }

    pub fn imports(&self) -> Vec<ModuleToken> {
        self.imports.read().unwrap().clone()
    }

    pub fn add_provider(&self, wrapper: Arc<InstanceWrapper>) {
        let type_id = wrapper.type_id;
        let mut providers = self.providers.write().unwrap();
        if !providers.contains_key(&type_id) {
            self.provider_order.write().unwrap().push(type_id);
        }
        providers.insert(type_id, wrapper);
    }

    pub fn get_provider(&self, type_id: &TypeId) -> Option<Arc<InstanceWrapper>> {
        self.providers.read().unwrap().get(type_id).cloned()
    }

    pub fn providers_ordered(&self) -> Vec<Arc<InstanceWrapper>> {
        let order = self.provider_order.read().unwrap();
        let map = self.providers.read().unwrap();
        order.iter().filter_map(|id| map.get(id).cloned()).collect()
    }

    pub fn add_export(&self, type_id: TypeId) {
        self.exports.write().unwrap().insert(type_id);
    }

    pub fn add_exported_module(&self, token: ModuleToken) {
        let mut exported = self.exported_modules.write().unwrap();
        if !exported.contains(&token) {
            exported.push(token);
        }
    }

    pub fn exports_provider(&self, type_id: &TypeId) -> bool {
        self.exports.read().unwrap().contains(type_id)
    }

    pub fn exported_modules(&self) -> Vec<ModuleToken> {
        self.exported_modules.read().unwrap().clone()
    }

    pub fn add_controller(
        &self,
        wrapper: Arc<InstanceWrapper>,
        registration: ControllerRegistration,
    ) {
        let type_id = wrapper.type_id;
        self.controllers.write().unwrap().insert(type_id, wrapper);
        self.controller_registrations
            .write()
            .unwrap()
            .push(registration);
    }

    pub fn get_controller(&self, type_id: &TypeId) -> Option<Arc<InstanceWrapper>> {
        self.controllers.read().unwrap().get(type_id).cloned()
    }

    pub fn controllers(&self) -> Vec<Arc<InstanceWrapper>> {
        self.controllers.read().unwrap().values().cloned().collect()
    }

    pub fn controller_registrations(&self) -> Vec<ControllerRegistration> {
        self.controller_registrations.read().unwrap().clone()
    }

    pub fn add_middlewares(&self, configs: Vec<MiddlewareConfig>) {
        self.middlewares.write().unwrap().extend(configs);
    }

    pub fn middlewares(&self) -> Vec<MiddlewareConfig> {
        self.middlewares.read().unwrap().clone()
    }

    pub fn all_wrappers(&self) -> Vec<Arc<InstanceWrapper>> {
        let mut all = self.providers_ordered();
        all.extend(self.controllers());
        all
    }
}
