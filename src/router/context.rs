use crate::{
    di::{ContextId, ModuleRef},
    error::{CoreError, HttpException},
    lifecycle::BoxFuture,
};
use axum::{
    Json,
    body::{Body as AxumBody, to_bytes},
    extract::Request,
    http::{HeaderMap, Method, StatusCode, Uri, request::Parts},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use std::{collections::HashMap, str::FromStr, sync::Arc};

pub(crate) const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Request context passed to controller endpoint handlers.
pub struct RouteContext {
    parts: Parts,
    body: Option<AxumBody>,
    params: HashMap<String, String>,
    context_id: ContextId,
    module_ref: ModuleRef,
}

impl RouteContext {
    pub fn new(
        req: Request,
        params: HashMap<String, String>,
        context_id: ContextId,
        module_ref: ModuleRef,
    ) -> Self {
        let (parts, body) = req.into_parts();
        Self {
            parts,
            body: Some(body),
            params,
            context_id,
            module_ref,
        }
    }

    pub fn method(&self) -> &Method {
        &self.parts.method
    }

    pub fn uri(&self) -> &Uri {
        &self.parts.uri
    }

    pub fn headers(&self) -> &HeaderMap {
        &self.parts.headers
    }

    pub fn extension<T: Clone + Send + Sync + 'static>(&self) -> Option<&T> {
        self.parts.extensions.get::<T>()
    }

    pub fn context_id(&self) -> ContextId {
        self.context_id
    }

    pub fn module_ref(&self) -> &ModuleRef {
        &self.module_ref
    }

    /// Resolves a provider (including `Scope::Request` and `Scope::Transient`) for this request.
    pub fn resolve<T: Send + Sync + 'static>(
        &self,
    ) -> impl std::future::Future<Output = Result<Arc<T>, CoreError>> + Send + 'static {
        let module_ref = self.module_ref.clone();
        let context_id = self.context_id;
        async move { module_ref.resolve::<T>(context_id).await }
    }

    /// Retrieves a captured path parameter as a string slice.
    pub fn param(&self, key: &str) -> Result<&str, HttpException> {
        self.params
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| HttpException::bad_request(format!("Missing path parameter '{key}'")))
    }

    /// Parses a captured path parameter into `T`.
    pub fn param_as<T: FromStr>(&self, key: &str) -> Result<T, HttpException> {
        let raw = self.param(key)?;
        raw.parse::<T>().map_err(|_| {
            HttpException::bad_request(format!("Invalid value '{raw}' for path parameter '{key}'"))
        })
    }

    /// Parses URL query parameters into `T` using key=value deserialization.
    pub fn query<T: DeserializeOwned>(&self) -> Result<T, HttpException> {
        let query_str = self.parts.uri.query().unwrap_or("");
        let map = parse_query_map(query_str);
        let value = serde_json::to_value(map)
            .map_err(|e| HttpException::bad_request(format!("Invalid query parameters: {e}")))?;
        serde_json::from_value::<T>(value)
            .map_err(|e| HttpException::bad_request(format!("Invalid query parameters: {e}")))
    }

    /// Consumes the request body and deserializes it from JSON into `T`.
    pub async fn json<T: DeserializeOwned>(mut self) -> Result<T, HttpException> {
        self.take_json().await
    }

    pub async fn take_json<T: DeserializeOwned>(&mut self) -> Result<T, HttpException> {
        let body = self
            .body
            .take()
            .ok_or_else(|| HttpException::bad_request("Request body has already been consumed"))?;
        let bytes = to_bytes(body, MAX_BODY_BYTES)
            .await
            .map_err(|e| HttpException::bad_request(format!("Failed to read request body: {e}")))?;
        serde_json::from_slice::<T>(&bytes)
            .map_err(|e| HttpException::bad_request(format!("Invalid JSON payload: {e}")))
    }

    pub async fn extract<E: FromRouteContext>(&mut self) -> Result<E, HttpException> {
        E::from_route_context(self).await
    }

    pub fn into_request(self) -> Request {
        Request::from_parts(self.parts, self.body.unwrap_or_else(AxumBody::empty))
    }
}

/// Typed extractor contract for non-macro handlers (`Body<T>`, `Param<T>`, `Query<T>`, `ReqInject<T>`).
pub trait FromRouteContext: Sized + Send {
    fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>>;
}

/// Extracts and deserializes a JSON request body.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned + Send> FromRouteContext for Body<T> {
    fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>> {
        Box::pin(async move { Ok(Self(ctx.take_json().await?)) })
    }
}

/// Extracts URL query parameters into `T`.
pub struct Query<T>(pub T);

impl<T: DeserializeOwned + Send> FromRouteContext for Query<T> {
    fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>> {
        Box::pin(async move { Ok(Self(ctx.query()?)) })
    }
}

/// Extracts the single path parameter and parses it into `T`.
pub struct Param<T>(pub T);

impl<T: FromStr + Send> FromRouteContext for Param<T> {
    fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>> {
        Box::pin(async move {
            let mut values = ctx.params.values();
            let raw = values
                .next()
                .ok_or_else(|| HttpException::bad_request("Missing path parameter"))?;
            if values.next().is_some() {
                return Err(HttpException::bad_request(
                    "Multiple path parameters present; use ctx.param_as(name) instead",
                ));
            }
            let parsed = raw.parse::<T>().map_err(|_| {
                HttpException::bad_request(format!("Invalid path parameter '{raw}'"))
            })?;
            Ok(Self(parsed))
        })
    }
}

/// Resolves a DI provider (`Default`, `Request`, or `Transient`) inside a typed handler.
pub struct ReqInject<T>(pub Arc<T>);

impl<T: Send + Sync + 'static> FromRouteContext for ReqInject<T> {
    fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>> {
        Box::pin(async move {
            let resolved = ctx.resolve::<T>().await?;
            Ok(Self(resolved))
        })
    }
}

macro_rules! impl_from_route_context_tuple {
    ($($name:ident),+) => {
        impl<$($name: FromRouteContext),+> FromRouteContext for ($($name,)+) {
            fn from_route_context(ctx: &mut RouteContext) -> BoxFuture<'_, Result<Self, HttpException>> {
                Box::pin(async move {
                    Ok(($($name::from_route_context(ctx).await?,)+))
                })
            }
        }
    };
}

impl_from_route_context_tuple!(A);
impl_from_route_context_tuple!(A, B);
impl_from_route_context_tuple!(A, B, C);
impl_from_route_context_tuple!(A, B, C, D);

/// Converts controller method return values into `Result<Response, HttpException>`.
pub trait IntoRouteResult {
    fn into_route_result(self) -> Result<Response, HttpException>;
}

impl<T, E> IntoRouteResult for Result<T, E>
where
    T: IntoResponse,
    E: Into<HttpException>,
{
    fn into_route_result(self) -> Result<Response, HttpException> {
        self.map(IntoResponse::into_response).map_err(Into::into)
    }
}

impl IntoRouteResult for Response {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(self)
    }
}

impl<T: serde::Serialize> IntoRouteResult for Json<T> {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(self.into_response())
    }
}

impl<T: serde::Serialize> IntoRouteResult for (StatusCode, Json<T>) {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(self.into_response())
    }
}

impl IntoRouteResult for &'static str {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(self.into_response())
    }
}

impl IntoRouteResult for String {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(self.into_response())
    }
}

impl IntoRouteResult for () {
    fn into_route_result(self) -> Result<Response, HttpException> {
        Ok(StatusCode::OK.into_response())
    }
}

pub(crate) fn parse_query_map(query: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    if query.is_empty() {
        return map;
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let value = if let Ok(num) = v.parse::<i64>() {
            serde_json::Value::Number(num.into())
        } else if v == "true" {
            serde_json::Value::Bool(true)
        } else if v == "false" {
            serde_json::Value::Bool(false)
        } else {
            serde_json::Value::String(v.to_string())
        };
        map.insert(k.to_string(), value);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_typed_query_values() {
        let map = parse_query_map("limit=10&active=true&q=rust");
        assert_eq!(map.get("limit"), Some(&json!(10)));
        assert_eq!(map.get("active"), Some(&json!(true)));
        assert_eq!(map.get("q"), Some(&json!("rust")));
    }
}
