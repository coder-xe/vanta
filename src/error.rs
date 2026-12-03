use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::fmt;

/// Internal framework errors covering bootstrap, module resolution, DI, and routing.
#[derive(Debug, Clone)]
pub enum CoreError {
    UnknownModule(String),
    CircularDependency {
        chain: String,
    },
    UnknownDependencies {
        module_name: String,
        provider_name: String,
        dependency_name: String,
    },
    ScopeMismatch(String),
    DuplicateRoute(String),
    BootstrapFailed(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownModule(name) => {
                write!(f, "Vanta could not select the given module ({name}).")
            }
            Self::CircularDependency { chain } => {
                write!(
                    f,
                    "A circular dependency has been detected inside the dependency graph: {chain}."
                )
            }
            Self::UnknownDependencies {
                module_name,
                provider_name,
                dependency_name,
            } => write!(
                f,
                "Vanta can't resolve dependencies of {provider_name} ({dependency_name}) in the {module_name} context. \
                Make sure {dependency_name} is registered in {module_name} or exported by an imported/global module."
            ),
            Self::ScopeMismatch(msg) => write!(f, "Scope mismatch: {msg}"),
            Self::DuplicateRoute(msg) => write!(f, "Route conflict: {msg}"),
            Self::BootstrapFailed(msg) => write!(f, "Bootstrap failed: {msg}"),
        }
    }
}

impl std::error::Error for CoreError {}

/// Standard HTTP exception serialized as `{ statusCode, message, error }`.
#[derive(Debug, Clone)]
pub struct HttpException {
    pub status: StatusCode,
    pub message: String,
    pub error: Option<String>,
    pub payload: Option<Value>,
}

impl HttpException {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            error: status.canonical_reason().map(str::to_string),
            payload: None,
        }
    }

    pub fn with_payload(status: StatusCode, payload: Value) -> Self {
        let message = payload
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| status.canonical_reason().unwrap_or("Error"))
            .to_string();
        Self {
            status,
            message,
            error: status.canonical_reason().map(str::to_string),
            payload: Some(payload),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    pub fn internal_server_error(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    pub fn to_json(&self) -> Value {
        if let Some(payload) = &self.payload {
            return payload.clone();
        }
        match &self.error {
            Some(err) => json!({
                "statusCode": self.status.as_u16(),
                "message": self.message,
                "error": err,
            }),
            None => json!({
                "statusCode": self.status.as_u16(),
                "message": self.message,
            }),
        }
    }
}

impl fmt::Display for HttpException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HttpException ({}): {}", self.status, self.message)
    }
}

impl std::error::Error for HttpException {}

impl IntoResponse for HttpException {
    fn into_response(self) -> Response {
        (self.status, Json(self.to_json())).into_response()
    }
}

impl From<CoreError> for HttpException {
    fn from(err: CoreError) -> Self {
        Self::internal_server_error(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_exception_serializes_standard_shape() {
        let ex = HttpException::bad_request("invalid id");
        assert_eq!(
            ex.to_json(),
            json!({
                "statusCode": 400,
                "message": "invalid id",
                "error": "Bad Request",
            })
        );
    }

    #[test]
    fn http_exception_with_payload_preserves_custom_json() {
        let payload = json!({ "statusCode": 422, "message": "unprocessable", "details": ["a"] });
        let ex = HttpException::with_payload(StatusCode::UNPROCESSABLE_ENTITY, payload.clone());
        assert_eq!(ex.message, "unprocessable");
        assert_eq!(ex.to_json(), payload);
    }
}
