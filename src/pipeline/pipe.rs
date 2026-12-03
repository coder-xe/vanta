use crate::{
    error::HttpException,
    lifecycle::BoxFuture,
    validation::{Validatable, ValidationSchema, Validator, ValidatorOptions},
};
use serde_json::Value;

/// Classification of the argument passed to a `PipeTransform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamType {
    Body,
    Query,
    Param,
    Custom,
}

/// Metadata describing a route input value passed into a pipe.
#[derive(Clone)]
pub struct ArgumentMetadata {
    pub param_type: ParamType,
    pub data: Option<String>,
    pub schema: Option<ValidationSchema>,
}

impl std::fmt::Debug for ArgumentMetadata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArgumentMetadata")
            .field("param_type", &self.param_type)
            .field("data", &self.data)
            .field("has_schema", &self.schema.is_some())
            .finish()
    }
}

/// Pipe contract for input validation and transformation.
pub trait PipeTransform: Send + Sync {
    fn transform<'a>(
        &'a self,
        value: Value,
        metadata: &'a ArgumentMetadata,
    ) -> BoxFuture<'a, Result<Value, HttpException>>;
}

/// Built-in pipe parsing path/query integer strings and validating integer values.
pub struct ParseIntPipe;

impl PipeTransform for ParseIntPipe {
    fn transform<'a>(
        &'a self,
        value: Value,
        metadata: &'a ArgumentMetadata,
    ) -> BoxFuture<'a, Result<Value, HttpException>> {
        Box::pin(async move {
            if metadata.param_type == ParamType::Body {
                return Ok(value);
            }
            match &value {
                Value::Number(n) if n.is_i64() || n.is_u64() => Ok(value),
                Value::String(s) => {
                    s.parse::<i64>()
                        .map(|n| Value::Number(n.into()))
                        .map_err(|_| {
                            HttpException::bad_request(
                                "Validation failed (numeric string is expected)",
                            )
                        })
                }
                _ => Err(HttpException::bad_request(
                    "Validation failed (numeric string is expected)",
                )),
            }
        })
    }
}

/// Built-in pipe validating required fields, whitelisting, and optional `class-validator` schemas.
#[derive(Default, Clone)]
pub struct ValidationPipe {
    required_fields: Vec<String>,
    allowed_fields: Vec<String>,
    whitelist: bool,
    forbid_non_whitelisted: bool,
    schema: Option<ValidationSchema>,
    validator_options: ValidatorOptions,
}

impl ValidationPipe {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures this pipe to validate incoming bodies against a [`ValidationSchema`].
    pub fn with_schema(mut self, schema: ValidationSchema) -> Self {
        self.schema = Some(schema);
        self
    }

    /// Configures this pipe to validate incoming bodies against a [`Validatable`] DTO type.
    pub fn for_dto<T: Validatable>(self) -> Self {
        self.with_schema(T::schema())
    }

    /// Configures [`ValidatorOptions`] used when validating against a schema.
    pub fn with_options(mut self, mut options: ValidatorOptions) -> Self {
        if self.whitelist {
            options.whitelist = true;
        }
        if self.forbid_non_whitelisted {
            options.forbid_non_whitelisted = true;
        }
        self.validator_options = options;
        self
    }

    pub fn require<I, S>(mut self, fields: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.required_fields
            .extend(fields.into_iter().map(Into::into));
        self
    }

    pub fn whitelist<I, S>(mut self, fields: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.whitelist = true;
        self.validator_options.whitelist = true;
        self.allowed_fields
            .extend(fields.into_iter().map(Into::into));
        self
    }

    pub fn forbid_non_whitelisted(mut self) -> Self {
        self.forbid_non_whitelisted = true;
        self.validator_options.forbid_non_whitelisted = true;
        self
    }
}

impl PipeTransform for ValidationPipe {
    fn transform<'a>(
        &'a self,
        mut value: Value,
        metadata: &'a ArgumentMetadata,
    ) -> BoxFuture<'a, Result<Value, HttpException>> {
        Box::pin(async move {
            if metadata.param_type != ParamType::Body {
                return Ok(value);
            }

            let active_schema = self.schema.as_ref().or(metadata.schema.as_ref());
            if let Some(schema) = active_schema {
                let errors = Validator::new()
                    .validate_value(schema, &mut value, &self.validator_options)
                    .await;
                if !errors.is_empty() {
                    let messages: Vec<String> = errors
                        .iter()
                        .flat_map(|e| e.constraints.values().cloned())
                        .collect();
                    let payload = serde_json::json!({
                        "statusCode": 400,
                        "message": if messages.is_empty() {
                            serde_json::json!(errors.iter().map(|e| e.to_string()).collect::<Vec<_>>())
                        } else {
                            serde_json::json!(messages)
                        },
                        "errors": errors,
                        "error": "Bad Request",
                    });
                    return Err(HttpException::with_payload(
                        axum::http::StatusCode::BAD_REQUEST,
                        payload,
                    ));
                }
                if self.required_fields.is_empty() && self.allowed_fields.is_empty() {
                    return Ok(value);
                }
            } else if self.required_fields.is_empty() && self.allowed_fields.is_empty() {
                return Ok(value);
            }

            let Some(obj) = value.as_object_mut() else {
                return Err(HttpException::bad_request(
                    "Validation failed: expected JSON object",
                ));
            };

            for field in &self.required_fields {
                let missing = match obj.get(field) {
                    None | Some(Value::Null) => true,
                    Some(Value::String(s)) if s.trim().is_empty() => true,
                    _ => false,
                };
                if missing {
                    return Err(HttpException::bad_request(format!(
                        "Validation failed: '{field}' should not be empty"
                    )));
                }
            }

            if self.whitelist || self.forbid_non_whitelisted {
                let unknown: Vec<String> = obj
                    .keys()
                    .filter(|k| !self.allowed_fields.contains(*k))
                    .cloned()
                    .collect();

                if self.forbid_non_whitelisted && !unknown.is_empty() {
                    return Err(HttpException::bad_request(format!(
                        "property {} should not exist",
                        unknown.join(", ")
                    )));
                }
                if self.whitelist {
                    for k in unknown {
                        obj.remove(&k);
                    }
                }
            }

            Ok(value)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn parse_int_pipe_accepts_numeric_strings_and_rejects_invalid() {
        let meta = ArgumentMetadata {
            param_type: ParamType::Param,
            data: Some("id".to_string()),
            schema: None,
        };
        let ok = ParseIntPipe
            .transform(Value::String("42".to_string()), &meta)
            .await
            .unwrap();
        assert_eq!(ok, json!(42));

        let err = ParseIntPipe
            .transform(Value::String("abc".to_string()), &meta)
            .await
            .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn validation_pipe_whitelists_and_checks_required_fields() {
        let meta = ArgumentMetadata {
            param_type: ParamType::Body,
            data: None,
            schema: None,
        };
        let pipe = ValidationPipe::new().require(["name"]).whitelist(["name"]);
        let cleaned = pipe
            .transform(json!({ "name": "vanta", "extra": 1 }), &meta)
            .await
            .unwrap();
        assert_eq!(cleaned, json!({ "name": "vanta" }));
    }
}
