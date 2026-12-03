//! Core validation types mirroring `class-validator`'s `ValidationError`,
//! `ValidatorOptions`, `ValidationArguments`, `ValidationOptions`, and constraints.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::BoxFuture;

/// Validation type constants matching `class-validator`'s `ValidationTypes`.
pub struct ValidationTypes;

impl ValidationTypes {
    pub const CUSTOM_VALIDATION: &'static str = "customValidation";
    pub const NESTED_VALIDATION: &'static str = "nestedValidation";
    pub const PROMISE_VALIDATION: &'static str = "promiseValidation";
    pub const CONDITIONAL_VALIDATION: &'static str = "conditionalValidation";
    pub const WHITELIST: &'static str = "whitelistValidation";
    pub const IS_DEFINED: &'static str = "isDefined";

    pub fn is_valid(kind: &str) -> bool {
        matches!(
            kind,
            Self::CUSTOM_VALIDATION
                | Self::NESTED_VALIDATION
                | Self::PROMISE_VALIDATION
                | Self::CONDITIONAL_VALIDATION
                | Self::WHITELIST
                | Self::IS_DEFINED
        )
    }
}

/// Arguments passed to custom constraint validators and dynamic message builders.
#[derive(Debug, Clone)]
pub struct ValidationArguments {
    /// Validating value.
    pub value: Value,
    /// Constraints configured for this validation rule.
    pub constraints: Vec<Value>,
    /// Name of the target struct or schema being validated.
    pub target_name: String,
    /// Full object being validated.
    pub object: Value,
    /// Name of the object's property being validated.
    pub property: String,
}

/// Message builder for a validation constraint: either a static template or a dynamic callback.
#[derive(Clone)]
pub enum MessageBuilder {
    Static(String),
    Dynamic(Arc<dyn Fn(&ValidationArguments) -> String + Send + Sync>),
}

impl fmt::Debug for MessageBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Static(s) => f.debug_tuple("Static").field(s).finish(),
            Self::Dynamic(_) => f.write_str("Dynamic(<fn>)"),
        }
    }
}

impl From<&str> for MessageBuilder {
    fn from(s: &str) -> Self {
        Self::Static(s.to_string())
    }
}

impl From<String> for MessageBuilder {
    fn from(s: String) -> Self {
        Self::Static(s)
    }
}

/// Predicate controlling whether validation runs on a property (`ValidateIf`).
pub type ValidateIfFn = Arc<dyn Fn(&Value, &Value) -> bool + Send + Sync>;

/// Per-rule options matching `class-validator`'s `ValidationOptions`.
#[derive(Clone, Default)]
pub struct ValidationOptions {
    /// Specifies if the validated value is an array and each item must be validated.
    pub each: bool,
    /// Custom error message or builder (`$value`, `$property`, `$target`, `$constraint1`, ...).
    pub message: Option<MessageBuilder>,
    /// Validation groups used for this rule.
    pub groups: Vec<String>,
    /// Indicates if validation must always run regardless of active groups.
    pub always: Option<bool>,
    /// Transient metadata attached to matching errors.
    pub context: Option<Value>,
    /// Conditional predicate `(object, value) -> bool`.
    pub validate_if: Option<ValidateIfFn>,
}

impl fmt::Debug for ValidationOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValidationOptions")
            .field("each", &self.each)
            .field("message", &self.message)
            .field("groups", &self.groups)
            .field("always", &self.always)
            .field("context", &self.context)
            .finish_non_exhaustive()
    }
}

impl ValidationOptions {
    pub fn with_message(mut self, message: impl Into<MessageBuilder>) -> Self {
        self.message = Some(message.into());
        self
    }

    pub fn with_each(mut self, each: bool) -> Self {
        self.each = each;
        self
    }

    pub fn with_groups<I, S>(mut self, groups: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.groups = groups.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_always(mut self, always: bool) -> Self {
        self.always = Some(always);
        self
    }

    pub fn with_context(mut self, context: Value) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_validate_if<F>(mut self, f: F) -> Self
    where
        F: Fn(&Value, &Value) -> bool + Send + Sync + 'static,
    {
        self.validate_if = Some(Arc::new(f));
        self
    }
}

/// Global options passed to `Validator` matching `class-validator`'s `ValidatorOptions`.
#[derive(Debug, Clone)]
pub struct ValidatorOptions {
    /// Emit extra debug warnings when metadata is missing.
    pub enable_debug_messages: bool,
    /// Skip validation of properties missing (`undefined`) from the JSON object.
    pub skip_undefined_properties: bool,
    /// Skip validation of properties whose value is `null`.
    pub skip_null_properties: bool,
    /// Skip validation of properties that are missing or `null`.
    pub skip_missing_properties: bool,
    /// Strip properties without any validation metadata/decorators.
    pub whitelist: bool,
    /// Instead of stripping non-whitelisted properties, emit validation errors.
    pub forbid_non_whitelisted: bool,
    /// Active validation groups.
    pub groups: Vec<String>,
    /// Default `always` value for rules without an explicit setting.
    pub always: bool,
    /// When true and `groups` is empty, ignore rules that declare one or more groups.
    pub strict_groups: bool,
    /// When true, suppress built-in default error messages when no custom message is provided.
    pub dismiss_default_messages: bool,
    /// Include `target` name in [`ValidationError`].
    pub expose_target: bool,
    /// Include offending `value` in [`ValidationError`].
    pub expose_value: bool,
    /// Fail validation when no validation metadata exists for the target (defaults to `true`).
    pub forbid_unknown_values: bool,
    /// Stop validating a property after its first failing constraint.
    pub stop_at_first_error: bool,
}

impl Default for ValidatorOptions {
    fn default() -> Self {
        Self {
            enable_debug_messages: false,
            skip_undefined_properties: false,
            skip_null_properties: false,
            skip_missing_properties: false,
            whitelist: false,
            forbid_non_whitelisted: false,
            groups: Vec::new(),
            always: false,
            strict_groups: false,
            dismiss_default_messages: false,
            expose_target: true,
            expose_value: true,
            forbid_unknown_values: true,
            stop_at_first_error: false,
        }
    }
}

/// Description of a property validation failure (mirrors `class-validator`'s `ValidationError`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ValidationError {
    /// Target struct or schema name (when `expose_target` is enabled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Property name (or array index for nested collections).
    pub property: String,
    /// Offending value (when `expose_value` is enabled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// Failed constraints mapped from constraint key to error message.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub constraints: BTreeMap<String, String>,
    /// Nested validation errors for object/array properties.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ValidationError>,
    /// Transient context values mapped by constraint key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub contexts: BTreeMap<String, Value>,
}

impl ValidationError {
    /// Formats this error recursively, mirroring `ValidationError.prototype.toString`.
    pub fn to_formatted_string(
        &self,
        should_decorate: bool,
        has_parent: bool,
        parent_path: &str,
        show_constraint_messages: bool,
    ) -> String {
        let bold_start = if should_decorate { "\x1b[1m" } else { "" };
        let bold_end = if should_decorate { "\x1b[22m" } else { "" };

        let constraints_str = if show_constraint_messages {
            self.constraints
                .values()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            self.constraints
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };

        let prop_constraint_failed = |prop_name: &str| {
            format!(
                " - property {bold_start}{parent_path}{prop_name}{bold_end} has failed the following constraints: {bold_start}{constraints_str}{bold_end} \n"
            )
        };

        if !has_parent {
            let target_name = self.target.as_deref().unwrap_or("an object");
            let mut out = format!(
                "An instance of {bold_start}{target_name}{bold_end} has failed the validation:\n"
            );
            if !self.constraints.is_empty() {
                out.push_str(&prop_constraint_failed(&self.property));
            }
            for child in &self.children {
                out.push_str(&child.to_formatted_string(
                    should_decorate,
                    true,
                    &self.property,
                    show_constraint_messages,
                ));
            }
            out
        } else {
            let formatted_prop = if self.property.parse::<usize>().is_ok() {
                format!("[{}]", self.property)
            } else if parent_path.is_empty() {
                self.property.clone()
            } else {
                format!(".{}", self.property)
            };

            if !self.constraints.is_empty() {
                prop_constraint_failed(&formatted_prop)
            } else {
                let next_parent = format!("{parent_path}{formatted_prop}");
                self.children
                    .iter()
                    .map(|c| {
                        c.to_formatted_string(
                            should_decorate,
                            true,
                            &next_parent,
                            show_constraint_messages,
                        )
                    })
                    .collect::<String>()
            }
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_formatted_string(false, false, "", true))
    }
}

/// Sync custom validator constraint (mirrors `ValidatorConstraintInterface`).
pub trait ValidatorConstraint: Send + Sync + 'static {
    /// Constraint identifier used as the key in `ValidationError.constraints`.
    fn name(&self) -> &str;

    /// Returns `true` if `value` satisfies the constraint.
    fn validate(&self, value: &Value, args: &ValidationArguments) -> bool;

    /// Default message when validation fails and no custom message is supplied.
    fn default_message(&self, args: &ValidationArguments) -> String {
        format!("{} failed validation", args.property)
    }
}

/// Async custom validator constraint (mirrors async `ValidatorConstraintInterface`).
pub trait AsyncValidatorConstraint: Send + Sync + 'static {
    /// Constraint identifier used as the key in `ValidationError.constraints`.
    fn name(&self) -> &str;

    /// Asynchronously validates `value`.
    fn validate<'a>(&'a self, value: &'a Value, args: &'a ValidationArguments)
    -> BoxFuture<'a, bool>;

    /// Default message when validation fails and no custom message is supplied.
    fn default_message(&self, args: &ValidationArguments) -> String {
        format!("{} failed validation", args.property)
    }
}

/// Converts a constraint JSON value into a readable string (`constraintToString`).
pub fn constraint_to_string(constraint: &Value) -> String {
    match constraint {
        Value::Array(items) => items
            .iter()
            .map(constraint_to_string)
            .collect::<Vec<_>>()
            .join(", "),
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// Replaces `$constraint1`, `$constraint2`, ..., `$value`, `$property`, `$target`
/// in validation messages (`ValidationUtils.replaceMessageSpecialTokens`).
pub fn replace_message_special_tokens(template: &str, args: &ValidationArguments) -> String {
    let mut out = template.to_string();
    for (idx, constraint) in args.constraints.iter().enumerate() {
        let token = format!("$constraint{}", idx + 1);
        out = out.replace(&token, &constraint_to_string(constraint));
    }

    let value_str = match &args.value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    if let Some(vs) = value_str {
        out = out.replace("$value", &vs);
    }

    out = out.replace("$property", &args.property);
    out = out.replace("$target", &args.target_name);
    out
}
