use crate::{
    di::{Injector, ModuleRef, ModuleToken, VantaContainer},
    error::CoreError,
    pipeline::{
        CanActivate, EnhancerEntry, ExceptionFilter, PipeTransform, VantaInterceptor,
        VantaMiddleware,
    },
};
use std::sync::{Arc, RwLock};

/// API versioning strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersioningType {
    Uri {
        default_version: Option<String>,
        prefix: String,
    },
    Header {
        header: String,
        default_version: Option<String>,
    },
    MediaType {
        key: String,
        default_version: Option<String>,
    },
}

impl VersioningType {
    pub fn uri() -> Self {
        Self::Uri {
            default_version: None,
            prefix: "v".to_string(),
        }
    }

    pub fn uri_with_default(default_version: impl Into<String>) -> Self {
        Self::Uri {
            default_version: Some(default_version.into()),
            prefix: "v".to_string(),
        }
    }

    pub fn header(header: impl Into<String>) -> Self {
        Self::Header {
            header: header.into(),
            default_version: None,
        }
    }

    pub fn media_type(key: impl Into<String>) -> Self {
        Self::MediaType {
            key: key.into(),
            default_version: None,
        }
    }
}

/// CORS configuration applied when `app.enable_cors(...)` is enabled.
#[derive(Debug, Clone)]
pub struct CorsOptions {
    pub allow_origin: String,
    pub allow_methods: String,
    pub allow_headers: String,
    pub allow_credentials: bool,
}

impl Default for CorsOptions {
    fn default() -> Self {
        Self::permissive()
    }
}

impl CorsOptions {
    pub fn permissive() -> Self {
        Self {
            allow_origin: "*".to_string(),
            allow_methods: "GET,HEAD,PUT,PATCH,POST,DELETE,OPTIONS".to_string(),
            allow_headers: "Content-Type,Authorization,X-Api-Key,X-Roles".to_string(),
            allow_credentials: false,
        }
    }
}

/// Module-aware global enhancer entry (`Option<ModuleToken>` is `Some` when declared by a module).
pub struct GlobalEnhancerEntry<T: ?Sized> {
    pub module_token: Option<ModuleToken>,
    pub entry: EnhancerEntry<T>,
}

impl<T: ?Sized> Clone for GlobalEnhancerEntry<T> {
    fn clone(&self) -> Self {
        Self {
            module_token: self.module_token.clone(),
            entry: self.entry.clone(),
        }
    }
}

struct GlobalEnhancerSlot<T: ?Sized> {
    entries: RwLock<Vec<GlobalEnhancerEntry<T>>>,
}

impl<T: ?Sized> Default for GlobalEnhancerSlot<T> {
    fn default() -> Self {
        Self {
            entries: RwLock::new(Vec::new()),
        }
    }
}

impl<T: ?Sized + Send + Sync + 'static> GlobalEnhancerSlot<T> {
    fn extend_instances(&self, items: impl IntoIterator<Item = Arc<T>>) {
        self.entries
            .write()
            .unwrap()
            .extend(items.into_iter().map(|item| GlobalEnhancerEntry {
                module_token: None,
                entry: EnhancerEntry::Instance(item),
            }));
    }

    fn push_entry(&self, module_token: Option<ModuleToken>, entry: EnhancerEntry<T>) {
        self.entries.write().unwrap().push(GlobalEnhancerEntry {
            module_token,
            entry,
        });
    }

    async fn resolve_all(
        &self,
        container: &Arc<VantaContainer>,
        injector: &Arc<Injector>,
        fallback_module_ref: &ModuleRef,
    ) -> Result<Vec<Arc<T>>, CoreError> {
        let items = self.entries.read().unwrap().clone();
        let mut resolved = Vec::with_capacity(items.len());
        for item in &items {
            let mref = match &item.module_token {
                Some(tok) => match container.get_module(tok) {
                    Some(m) => ModuleRef::new(container.clone(), m, injector.clone()),
                    None => fallback_module_ref.clone(),
                },
                None => fallback_module_ref.clone(),
            };
            resolved.push(item.entry.resolve(&mref).await?);
        }
        Ok(resolved)
    }
}

/// Stores application-wide configuration, global prefixes, versioning, CORS, and global enhancers.
#[derive(Default)]
pub struct ApplicationConfig {
    global_prefix: RwLock<String>,
    global_prefix_excludes: RwLock<Vec<String>>,
    versioning: RwLock<Option<VersioningType>>,
    cors: RwLock<Option<CorsOptions>>,
    global_middlewares: RwLock<Vec<Arc<dyn VantaMiddleware>>>,
    global_guards: GlobalEnhancerSlot<dyn CanActivate>,
    global_interceptors: GlobalEnhancerSlot<dyn VantaInterceptor>,
    global_pipes: GlobalEnhancerSlot<dyn PipeTransform>,
    global_filters: GlobalEnhancerSlot<dyn ExceptionFilter>,
}

impl ApplicationConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_global_prefix(&self, prefix: impl Into<String>) {
        *self.global_prefix.write().unwrap() = prefix.into();
    }

    pub fn get_global_prefix(&self) -> String {
        self.global_prefix.read().unwrap().clone()
    }

    pub fn set_global_prefix_excludes(&self, excludes: Vec<String>) {
        *self.global_prefix_excludes.write().unwrap() = excludes;
    }

    pub fn get_global_prefix_excludes(&self) -> Vec<String> {
        self.global_prefix_excludes.read().unwrap().clone()
    }

    pub fn enable_versioning(&self, options: VersioningType) {
        *self.versioning.write().unwrap() = Some(options);
    }

    pub fn get_versioning(&self) -> Option<VersioningType> {
        self.versioning.read().unwrap().clone()
    }

    pub fn enable_cors(&self, options: CorsOptions) {
        *self.cors.write().unwrap() = Some(options);
    }

    pub fn get_cors(&self) -> Option<CorsOptions> {
        self.cors.read().unwrap().clone()
    }

    pub fn use_global_middleware(&self, middleware: Arc<dyn VantaMiddleware>) {
        self.global_middlewares.write().unwrap().push(middleware);
    }

    pub fn get_global_middlewares(&self) -> Vec<Arc<dyn VantaMiddleware>> {
        self.global_middlewares.read().unwrap().clone()
    }

    pub fn use_global_guards(&self, guards: impl IntoIterator<Item = Arc<dyn CanActivate>>) {
        self.global_guards.extend_instances(guards);
    }

    pub fn add_global_guard_entry(
        &self,
        module_token: Option<ModuleToken>,
        entry: EnhancerEntry<dyn CanActivate>,
    ) {
        self.global_guards.push_entry(module_token, entry);
    }

    pub async fn resolve_global_guards(
        &self,
        container: &Arc<VantaContainer>,
        injector: &Arc<Injector>,
        fallback_module_ref: &ModuleRef,
    ) -> Result<Vec<Arc<dyn CanActivate>>, CoreError> {
        self.global_guards
            .resolve_all(container, injector, fallback_module_ref)
            .await
    }

    pub fn use_global_interceptors(
        &self,
        interceptors: impl IntoIterator<Item = Arc<dyn VantaInterceptor>>,
    ) {
        self.global_interceptors.extend_instances(interceptors);
    }

    pub fn add_global_interceptor_entry(
        &self,
        module_token: Option<ModuleToken>,
        entry: EnhancerEntry<dyn VantaInterceptor>,
    ) {
        self.global_interceptors.push_entry(module_token, entry);
    }

    pub async fn resolve_global_interceptors(
        &self,
        container: &Arc<VantaContainer>,
        injector: &Arc<Injector>,
        fallback_module_ref: &ModuleRef,
    ) -> Result<Vec<Arc<dyn VantaInterceptor>>, CoreError> {
        self.global_interceptors
            .resolve_all(container, injector, fallback_module_ref)
            .await
    }

    pub fn use_global_pipes(&self, pipes: impl IntoIterator<Item = Arc<dyn PipeTransform>>) {
        self.global_pipes.extend_instances(pipes);
    }

    pub fn add_global_pipe_entry(
        &self,
        module_token: Option<ModuleToken>,
        entry: EnhancerEntry<dyn PipeTransform>,
    ) {
        self.global_pipes.push_entry(module_token, entry);
    }

    pub async fn resolve_global_pipes(
        &self,
        container: &Arc<VantaContainer>,
        injector: &Arc<Injector>,
        fallback_module_ref: &ModuleRef,
    ) -> Result<Vec<Arc<dyn PipeTransform>>, CoreError> {
        self.global_pipes
            .resolve_all(container, injector, fallback_module_ref)
            .await
    }

    pub fn use_global_filters(&self, filters: impl IntoIterator<Item = Arc<dyn ExceptionFilter>>) {
        self.global_filters.extend_instances(filters);
    }

    pub fn add_global_filter_entry(
        &self,
        module_token: Option<ModuleToken>,
        entry: EnhancerEntry<dyn ExceptionFilter>,
    ) {
        self.global_filters.push_entry(module_token, entry);
    }

    pub async fn resolve_global_filters(
        &self,
        container: &Arc<VantaContainer>,
        injector: &Arc<Injector>,
        fallback_module_ref: &ModuleRef,
    ) -> Result<Vec<Arc<dyn ExceptionFilter>>, CoreError> {
        self.global_filters
            .resolve_all(container, injector, fallback_module_ref)
            .await
    }
}
