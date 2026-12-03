use crate::{
    di::{Injectable, ModuleRef, STATIC_CONTEXT},
    error::CoreError,
    lifecycle::BoxFuture,
};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

pub mod context;
pub mod filter;
pub mod guard;
pub mod interceptor;
pub mod middleware;
pub mod pipe;

pub use context::{ExecutionContext, Reflector};
pub use filter::{BaseExceptionFilter, ExceptionFilter};
pub use guard::CanActivate;
pub use interceptor::{CallHandler, LoggingInterceptor, VantaInterceptor};

/// NestJS-style provider token for registering a global guard inside `#[module(providers = [...])]`.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, Default)]
pub struct APP_GUARD;

/// NestJS-style provider token for registering a global interceptor inside `#[module(providers = [...])]`.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, Default)]
pub struct APP_INTERCEPTOR;

/// NestJS-style provider token for registering a global pipe inside `#[module(providers = [...])]`.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, Default)]
pub struct APP_PIPE;

/// NestJS-style provider token for registering a global exception filter inside `#[module(providers = [...])]`.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, Default)]
pub struct APP_FILTER;
pub use middleware::{
    MiddlewareConfig, MiddlewareConfigProxy, MiddlewareConsumer, MiddlewareEntry, MiddlewareNext,
    MiddlewareRoute, VantaMiddleware,
};
pub use pipe::{ArgumentMetadata, ParamType, ParseIntPipe, PipeTransform, ValidationPipe};

/// Metadata map attached to controllers and route handlers (`@SetMetadata` equivalent).
pub type MetadataMap = HashMap<String, Value>;

/// Factory resolving a DI-managed enhancer (`CanActivate`, `VantaInterceptor`, `PipeTransform`, `ExceptionFilter`, `VantaMiddleware`).
pub type EnhancerFactory<T> =
    Arc<dyn Fn(ModuleRef) -> BoxFuture<'static, Result<Arc<T>, CoreError>> + Send + Sync>;

/// Either a pre-built enhancer instance or a DI-resolved factory.
pub enum EnhancerEntry<T: ?Sized> {
    Instance(Arc<T>),
    Factory(EnhancerFactory<T>),
}

impl<T: ?Sized> Clone for EnhancerEntry<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Instance(inst) => Self::Instance(inst.clone()),
            Self::Factory(fac) => Self::Factory(fac.clone()),
        }
    }
}

impl<T: ?Sized + Send + Sync + 'static> EnhancerEntry<T> {
    pub fn from_provider<P: Injectable>(coerce: fn(Arc<P>) -> Arc<T>) -> Self {
        Self::Factory(Arc::new(move |module_ref| {
            Box::pin(async move {
                let inst = match module_ref.get::<P>().await {
                    Ok(inst) => inst,
                    Err(CoreError::UnknownDependencies { .. }) => {
                        Arc::new(P::inject(module_ref, STATIC_CONTEXT).await?)
                    }
                    Err(err) => return Err(err),
                };
                Ok(coerce(inst))
            })
        }))
    }

    pub async fn resolve(&self, module_ref: &ModuleRef) -> Result<Arc<T>, CoreError> {
        match self {
            Self::Instance(inst) => Ok(inst.clone()),
            Self::Factory(factory) => factory(module_ref.clone()).await,
        }
    }
}

/// Resolves a list of `EnhancerEntry<T>` using `module_ref`.
pub async fn resolve_enhancers<T: ?Sized + Send + Sync + 'static>(
    entries: &[EnhancerEntry<T>],
    module_ref: &ModuleRef,
) -> Result<Vec<Arc<T>>, CoreError> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        out.push(entry.resolve(module_ref).await?);
    }
    Ok(out)
}
