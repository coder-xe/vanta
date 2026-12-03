//! `ValidationSchema`, `ValidationExecutor`, and `Validator` mirroring
//! `class-validator`'s metadata-driven execution engine.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::core::BoxFuture;
use crate::di::{ContextId, Injectable, ModuleRef};
use crate::error::CoreError;
use crate::module::{ModuleBuilder, ModuleDefinition, VantaModule};

use super::types::{
    AsyncValidatorConstraint, MessageBuilder, ValidateIfFn, ValidationArguments, ValidationError,
    ValidationOptions, ValidationTypes, ValidatorConstraint, ValidatorOptions,
    replace_message_special_tokens,
};

pub type SyncCheckFn = Arc<dyn Fn(&Value) -> bool + Send + Sync>;
pub type SchemaBuilderFn = Arc<dyn Fn() -> ValidationSchema + Send + Sync>;

/// Specific validation rule applied to a property.
#[derive(Clone)]
pub enum RuleKind {
    /// Marks a property as allowed (whitelisted) without adding constraints.
    Allow,
    /// Requires the property to be defined (non-null and present), bypassing skip-missing flags.
    IsDefined,
    /// Skips remaining validations on this property if missing or `null`.
    IsOptional,
    /// Conditional predicate `(object, value) -> bool`.
    ValidateIf(ValidateIfFn),
    /// Recursively validates a nested object or array of objects against a child schema.
    ValidateNested(SchemaBuilderFn),
    /// Built-in or inline synchronous rule.
    Sync {
        name: String,
        constraints: Vec<Value>,
        default_message: String,
        check: SyncCheckFn,
    },
    /// User-defined synchronous [`ValidatorConstraint`].
    Custom(Arc<dyn ValidatorConstraint>),
    /// User-defined asynchronous [`AsyncValidatorConstraint`].
    AsyncCustom(Arc<dyn AsyncValidatorConstraint>),
}

/// A single validation rule bound to a property with [`ValidationOptions`].
#[derive(Clone)]
pub struct PropertyRule {
    pub kind: RuleKind,
    pub options: ValidationOptions,
}

impl PropertyRule {
    pub fn new(kind: RuleKind, options: ValidationOptions) -> Self {
        Self { kind, options }
    }

    pub fn sync(
        name: impl Into<String>,
        constraints: Vec<Value>,
        default_message: impl Into<String>,
        options: ValidationOptions,
        check: impl Fn(&Value) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind: RuleKind::Sync {
                name: name.into(),
                constraints,
                default_message: default_message.into(),
                check: Arc::new(check),
            },
            options,
        }
    }
}

/// Validation schema describing all property rules for a DTO/struct or dynamic schema.
#[derive(Clone, Default)]
pub struct ValidationSchema {
    pub name: String,
    pub properties: BTreeMap<String, Vec<PropertyRule>>,
}

impl ValidationSchema {
    /// Creates an empty [`ValidationSchema`] for `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            properties: BTreeMap::new(),
        }
    }

    /// Appends a [`PropertyRule`] for `property`.
    pub fn add_rule(mut self, property: impl Into<String>, rule: PropertyRule) -> Self {
        self.properties
            .entry(property.into())
            .or_default()
            .push(rule);
        self
    }

    /// Appends a [`PropertyRule`] in place.
    pub fn push_rule(&mut self, property: impl Into<String>, rule: PropertyRule) {
        self.properties
            .entry(property.into())
            .or_default()
            .push(rule);
    }

    /// Returns `true` if the schema contains at least one property rule.
    pub fn is_empty(&self) -> bool {
        self.properties.values().all(Vec::is_empty)
    }

    /// Filters rules for `property` matching active `groups`, `strict_groups`, and `always`.
    fn rules_for_property(&self, property: &str, options: &ValidatorOptions) -> Vec<PropertyRule> {
        let Some(rules) = self.properties.get(property) else {
            return Vec::new();
        };
        rules
            .iter()
            .filter(|rule| rule_matches_groups(rule, options))
            .cloned()
            .collect()
    }
}

fn rule_matches_groups(rule: &PropertyRule, options: &ValidatorOptions) -> bool {
    let always = match rule.options.always {
        Some(a) => a,
        None if !rule.options.groups.is_empty() => false,
        None => options.always,
    };
    if always {
        return true;
    }
    if options.strict_groups && options.groups.is_empty() && !rule.options.groups.is_empty() {
        return false;
    }
    if !options.groups.is_empty() {
        return rule
            .options
            .groups
            .iter()
            .any(|g| options.groups.contains(g));
    }
    true
}

/// Trait implemented by DTO structs (manually or via `#[derive(Validate)]`) to supply a [`ValidationSchema`].
pub trait Validatable: Serialize {
    /// Returns the validation schema for this struct.
    fn schema() -> ValidationSchema;
}

/// Compile-time autoref probe used by `#[controller]` to extract `ValidationSchema`
/// from any `#[body]` DTO that implements [`Validatable`], returning `None` otherwise.
pub struct BodySchemaProbe<T>(std::marker::PhantomData<fn() -> T>);

impl<T> BodySchemaProbe<T> {
    pub const fn new() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<T> Default for BodySchemaProbe<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Trait resolved when a `#[body]` type implements [`Validatable`].
pub trait HasBodyValidationSchema {
    fn vanta_body_schema(&self) -> Option<ValidationSchema>;
}

impl<T: Validatable> HasBodyValidationSchema for BodySchemaProbe<T> {
    fn vanta_body_schema(&self) -> Option<ValidationSchema> {
        Some(T::schema())
    }
}

/// Fallback trait resolved when a `#[body]` type does not implement [`Validatable`].
pub trait NoBodyValidationSchema {
    fn vanta_body_schema(&self) -> Option<ValidationSchema> {
        None
    }
}

impl<T> NoBodyValidationSchema for &BodySchemaProbe<T> {}

/// Executes validation against a JSON [`Value`] and [`ValidationSchema`].
pub struct ValidationExecutor<'a> {
    options: &'a ValidatorOptions,
    ignore_async: bool,
}

impl<'a> ValidationExecutor<'a> {
    pub fn new(options: &'a ValidatorOptions, ignore_async: bool) -> Self {
        Self {
            options,
            ignore_async,
        }
    }

    /// Validates `root` synchronously against `schema`.
    pub fn execute_sync(
        &self,
        schema: &ValidationSchema,
        root: &mut Value,
    ) -> Vec<ValidationError> {
        let mut errors = Vec::new();
        self.execute_inner_sync(schema, root, &mut errors);
        strip_empty_errors(errors)
    }

    /// Validates `root` asynchronously (including `AsyncValidatorConstraint` rules) against `schema`.
    pub async fn execute_async(
        &self,
        schema: &ValidationSchema,
        root: &mut Value,
    ) -> Vec<ValidationError> {
        let mut errors = Vec::new();
        self.execute_inner_async(schema, root, &mut errors).await;
        strip_empty_errors(errors)
    }

    fn execute_inner_sync(
        &self,
        schema: &ValidationSchema,
        root: &mut Value,
        errors: &mut Vec<ValidationError>,
    ) {
        if self.check_unknown_or_non_object(schema, root, errors) {
            return;
        }
        if self.options.whitelist {
            self.apply_whitelist(schema, root, errors);
        }

        let snapshot = root.clone();
        let obj = root.as_object();
        for prop in schema.properties.keys() {
            let rules = schema.rules_for_property(prop, self.options);
            if rules.is_empty() {
                continue;
            }
            let (is_undefined, value) = match obj.and_then(|m| m.get(prop)) {
                Some(v) => (false, v.clone()),
                None => (true, Value::Null),
            };
            let mut err = self.make_error(&schema.name, prop, &value);
            self.validate_property_sync(
                &schema.name,
                &snapshot,
                prop,
                is_undefined,
                &value,
                &rules,
                &mut err,
            );
            errors.push(err);
        }
    }

    fn execute_inner_async<'b>(
        &'b self,
        schema: &'b ValidationSchema,
        root: &'b mut Value,
        errors: &'b mut Vec<ValidationError>,
    ) -> BoxFuture<'b, ()> {
        Box::pin(async move {
            if self.check_unknown_or_non_object(schema, root, errors) {
                return;
            }
            if self.options.whitelist {
                self.apply_whitelist(schema, root, errors);
            }

            let snapshot = root.clone();
            let props: Vec<String> = schema.properties.keys().cloned().collect();
            for prop in props {
                let rules = schema.rules_for_property(&prop, self.options);
                if rules.is_empty() {
                    continue;
                }
                let (is_undefined, value) = match snapshot.as_object().and_then(|m| m.get(&prop)) {
                    Some(v) => (false, v.clone()),
                    None => (true, Value::Null),
                };
                let mut err = self.make_error(&schema.name, &prop, &value);
                self.validate_property_async(
                    &schema.name,
                    &snapshot,
                    &prop,
                    is_undefined,
                    &value,
                    &rules,
                    &mut err,
                )
                .await;
                errors.push(err);
            }
        })
    }

    fn check_unknown_or_non_object(
        &self,
        schema: &ValidationSchema,
        root: &Value,
        errors: &mut Vec<ValidationError>,
    ) -> bool {
        let has_any_rule = schema
            .properties
            .keys()
            .any(|k| !schema.rules_for_property(k, self.options).is_empty());

        if (self.options.forbid_unknown_values && !has_any_rule) || !root.is_object() {
            let mut err = ValidationError::default();
            if self.options.expose_target {
                err.target = Some(schema.name.clone());
            }
            err.constraints.insert(
                "unknownValue".to_string(),
                "an unknown value was passed to the validate function".to_string(),
            );
            errors.push(err);
            return true;
        }
        false
    }

    fn apply_whitelist(
        &self,
        schema: &ValidationSchema,
        root: &mut Value,
        errors: &mut Vec<ValidationError>,
    ) {
        let Some(map) = root.as_object_mut() else {
            return;
        };
        let extra_keys: Vec<String> = map
            .keys()
            .filter(|k| schema.rules_for_property(k, self.options).is_empty())
            .cloned()
            .collect();

        if extra_keys.is_empty() {
            return;
        }

        if self.options.forbid_non_whitelisted {
            for prop in extra_keys {
                let val = map.get(&prop).cloned().unwrap_or(Value::Null);
                let mut err = self.make_error(&schema.name, &prop, &val);
                err.constraints.insert(
                    ValidationTypes::WHITELIST.to_string(),
                    format!("property {prop} should not exist"),
                );
                errors.push(err);
            }
        } else {
            for prop in extra_keys {
                map.remove(&prop);
            }
        }
    }

    fn make_error(&self, target_name: &str, property: &str, value: &Value) -> ValidationError {
        let mut err = ValidationError {
            property: property.to_string(),
            ..Default::default()
        };
        if self.options.expose_target {
            err.target = Some(target_name.to_string());
        }
        if self.options.expose_value {
            err.value = Some(value.clone());
        }
        err
    }

    fn should_skip_property(&self, is_undefined: bool, value: &Value, rules: &[PropertyRule]) -> bool {
        if (is_undefined || value.is_null())
            && rules.iter().any(|r| matches!(r.kind, RuleKind::IsOptional))
        {
            return true;
        }
        if is_undefined && self.options.skip_undefined_properties {
            return true;
        }
        if !is_undefined && value.is_null() && self.options.skip_null_properties {
            return true;
        }
        if (is_undefined || value.is_null()) && self.options.skip_missing_properties {
            return true;
        }
        false
    }

    fn check_conditional(&self, object: &Value, value: &Value, rules: &[PropertyRule]) -> bool {
        for rule in rules {
            if let RuleKind::ValidateIf(pred) = &rule.kind
                && !pred(object, value)
            {
                return false;
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn validate_property_sync(
        &self,
        target_name: &str,
        object: &Value,
        property: &str,
        is_undefined: bool,
        value: &Value,
        rules: &[PropertyRule],
        err: &mut ValidationError,
    ) {
        if !self.check_conditional(object, value, rules) {
            return;
        }

        // Handle IS_DEFINED first regardless of skip_* flags
        for rule in rules {
            if matches!(rule.kind, RuleKind::IsDefined) && (is_undefined || value.is_null()) {
                self.record_error(
                    err,
                    ValidationTypes::IS_DEFINED,
                    "$property should not be null or undefined",
                    &[],
                    target_name,
                    object,
                    property,
                    value,
                    &rule.options,
                );
            }
        }

        if self.should_skip_property(is_undefined, value, rules) {
            return;
        }

        for rule in rules {
            if self.options.stop_at_first_error && !err.constraints.is_empty() {
                break;
            }
            if let Some(pred) = &rule.options.validate_if
                && !pred(object, value)
            {
                continue;
            }

            match &rule.kind {
                RuleKind::Allow | RuleKind::IsDefined | RuleKind::IsOptional | RuleKind::ValidateIf(_) => {}
                RuleKind::Sync {
                    name,
                    constraints,
                    default_message,
                    check,
                } => {
                    let ok = eval_each(value, rule.options.each, |item| check(item));
                    if !ok {
                        self.record_error(
                            err,
                            name,
                            default_message,
                            constraints,
                            target_name,
                            object,
                            property,
                            value,
                            &rule.options,
                        );
                    }
                }
                RuleKind::Custom(constraint) => {
                    let args = ValidationArguments {
                        value: value.clone(),
                        constraints: Vec::new(),
                        target_name: target_name.to_string(),
                        object: object.clone(),
                        property: property.to_string(),
                    };
                    let ok = eval_each(value, rule.options.each, |item| {
                        let mut item_args = args.clone();
                        item_args.value = item.clone();
                        constraint.validate(item, &item_args)
                    });
                    if !ok {
                        let default_msg = constraint.default_message(&args);
                        self.record_error(
                            err,
                            constraint.name(),
                            &default_msg,
                            &[],
                            target_name,
                            object,
                            property,
                            value,
                            &rule.options,
                        );
                    }
                }
                RuleKind::AsyncCustom(_) => {
                    // Sync mode skips async validations just like class-validator.validateSync
                }
                RuleKind::ValidateNested(builder) => {
                    self.validate_nested_sync(&builder(), value, &rule.options, err);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn validate_property_async<'b>(
        &'b self,
        target_name: &'b str,
        object: &'b Value,
        property: &'b str,
        is_undefined: bool,
        value: &'b Value,
        rules: &'b [PropertyRule],
        err: &'b mut ValidationError,
    ) -> BoxFuture<'b, ()> {
        Box::pin(async move {
            if !self.check_conditional(object, value, rules) {
                return;
            }

            for rule in rules {
                if matches!(rule.kind, RuleKind::IsDefined) && (is_undefined || value.is_null()) {
                    self.record_error(
                        err,
                        ValidationTypes::IS_DEFINED,
                        "$property should not be null or undefined",
                        &[],
                        target_name,
                        object,
                        property,
                        value,
                        &rule.options,
                    );
                }
            }

            if self.should_skip_property(is_undefined, value, rules) {
                return;
            }

            for rule in rules {
                if self.options.stop_at_first_error && !err.constraints.is_empty() {
                    break;
                }
                if let Some(pred) = &rule.options.validate_if
                    && !pred(object, value)
                {
                    continue;
                }

                match &rule.kind {
                    RuleKind::Allow
                    | RuleKind::IsDefined
                    | RuleKind::IsOptional
                    | RuleKind::ValidateIf(_) => {}
                    RuleKind::Sync {
                        name,
                        constraints,
                        default_message,
                        check,
                    } => {
                        let ok = eval_each(value, rule.options.each, |item| check(item));
                        if !ok {
                            self.record_error(
                                err,
                                name,
                                default_message,
                                constraints,
                                target_name,
                                object,
                                property,
                                value,
                                &rule.options,
                            );
                        }
                    }
                    RuleKind::Custom(constraint) => {
                        let args = ValidationArguments {
                            value: value.clone(),
                            constraints: Vec::new(),
                            target_name: target_name.to_string(),
                            object: object.clone(),
                            property: property.to_string(),
                        };
                        let ok = eval_each(value, rule.options.each, |item| {
                            let mut item_args = args.clone();
                            item_args.value = item.clone();
                            constraint.validate(item, &item_args)
                        });
                        if !ok {
                            let default_msg = constraint.default_message(&args);
                            self.record_error(
                                err,
                                constraint.name(),
                                &default_msg,
                                &[],
                                target_name,
                                object,
                                property,
                                value,
                                &rule.options,
                            );
                        }
                    }
                    RuleKind::AsyncCustom(constraint) => {
                        if self.ignore_async {
                            continue;
                        }
                        let args = ValidationArguments {
                            value: value.clone(),
                            constraints: Vec::new(),
                            target_name: target_name.to_string(),
                            object: object.clone(),
                            property: property.to_string(),
                        };
                        let ok = if rule.options.each && value.is_array() {
                            let mut all_ok = true;
                            for item in value.as_array().expect("array") {
                                let mut item_args = args.clone();
                                item_args.value = item.clone();
                                if !constraint.validate(item, &item_args).await {
                                    all_ok = false;
                                }
                            }
                            all_ok
                        } else {
                            constraint.validate(value, &args).await
                        };
                        if !ok {
                            let default_msg = constraint.default_message(&args);
                            self.record_error(
                                err,
                                constraint.name(),
                                &default_msg,
                                &[],
                                target_name,
                                object,
                                property,
                                value,
                                &rule.options,
                            );
                        }
                    }
                    RuleKind::ValidateNested(builder) => {
                        self.validate_nested_async(&builder(), value, &rule.options, err)
                            .await;
                    }
                }
            }
        })
    }

    fn validate_nested_sync(
        &self,
        child_schema: &ValidationSchema,
        value: &Value,
        options: &ValidationOptions,
        parent_err: &mut ValidationError,
    ) {
        if value.is_null() {
            return;
        }
        if let Some(items) = value.as_array() {
            for (idx, item) in items.iter().enumerate() {
                if item.is_object() {
                    let mut child_copy = item.clone();
                    let mut grand_children = Vec::new();
                    self.execute_inner_sync(child_schema, &mut child_copy, &mut grand_children);
                    let mut idx_err = self.make_error(&child_schema.name, &idx.to_string(), item);
                    idx_err.children = strip_empty_errors(grand_children);
                    if !idx_err.children.is_empty() {
                        parent_err.children.push(idx_err);
                    }
                } else {
                    let mut idx_err = self.make_error(&child_schema.name, &idx.to_string(), item);
                    idx_err.constraints.insert(
                        ValidationTypes::NESTED_VALIDATION.to_string(),
                        "each value in nested property must be either object or array".to_string(),
                    );
                    parent_err.children.push(idx_err);
                }
            }
        } else if value.is_object() {
            let mut child_copy = value.clone();
            self.execute_inner_sync(child_schema, &mut child_copy, &mut parent_err.children);
        } else {
            let msg = match &options.message {
                Some(MessageBuilder::Static(s)) => s.clone(),
                _ => format!(
                    "nested property {} must be either object or array",
                    parent_err.property
                ),
            };
            parent_err
                .constraints
                .insert(ValidationTypes::NESTED_VALIDATION.to_string(), msg);
        }
    }

    fn validate_nested_async<'b>(
        &'b self,
        child_schema: &'b ValidationSchema,
        value: &'b Value,
        options: &'b ValidationOptions,
        parent_err: &'b mut ValidationError,
    ) -> BoxFuture<'b, ()> {
        Box::pin(async move {
            if value.is_null() {
                return;
            }
            if let Some(items) = value.as_array() {
                for (idx, item) in items.iter().enumerate() {
                    if item.is_object() {
                        let mut child_copy = item.clone();
                        let mut grand_children = Vec::new();
                        self.execute_inner_async(
                            child_schema,
                            &mut child_copy,
                            &mut grand_children,
                        )
                        .await;
                        let mut idx_err =
                            self.make_error(&child_schema.name, &idx.to_string(), item);
                        idx_err.children = strip_empty_errors(grand_children);
                        if !idx_err.children.is_empty() {
                            parent_err.children.push(idx_err);
                        }
                    } else {
                        let mut idx_err =
                            self.make_error(&child_schema.name, &idx.to_string(), item);
                        idx_err.constraints.insert(
                            ValidationTypes::NESTED_VALIDATION.to_string(),
                            "each value in nested property must be either object or array"
                                .to_string(),
                        );
                        parent_err.children.push(idx_err);
                    }
                }
            } else if value.is_object() {
                let mut child_copy = value.clone();
                self.execute_inner_async(child_schema, &mut child_copy, &mut parent_err.children)
                    .await;
            } else {
                let msg = match &options.message {
                    Some(MessageBuilder::Static(s)) => s.clone(),
                    _ => format!(
                        "nested property {} must be either object or array",
                        parent_err.property
                    ),
                };
                parent_err
                    .constraints
                    .insert(ValidationTypes::NESTED_VALIDATION.to_string(), msg);
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn record_error(
        &self,
        err: &mut ValidationError,
        constraint_key: &str,
        default_template: &str,
        constraints: &[Value],
        target_name: &str,
        object: &Value,
        property: &str,
        value: &Value,
        rule_options: &ValidationOptions,
    ) {
        let args = ValidationArguments {
            value: value.clone(),
            constraints: constraints.to_vec(),
            target_name: target_name.to_string(),
            object: object.clone(),
            property: property.to_string(),
        };

        let raw_message = match &rule_options.message {
            Some(MessageBuilder::Static(s)) => s.clone(),
            Some(MessageBuilder::Dynamic(f)) => f(&args),
            None if !self.options.dismiss_default_messages => default_template.to_string(),
            None => String::new(),
        };

        let formatted = replace_message_special_tokens(&raw_message, &args);
        err.constraints
            .insert(constraint_key.to_string(), formatted);

        if let Some(ctx) = &rule_options.context {
            err.contexts.insert(constraint_key.to_string(), ctx.clone());
        }
    }
}

fn eval_each(value: &Value, each: bool, check: impl Fn(&Value) -> bool) -> bool {
    if each && let Some(items) = value.as_array() {
        return items.iter().all(check);
    }
    check(value)
}

fn strip_empty_errors(errors: Vec<ValidationError>) -> Vec<ValidationError> {
    errors
        .into_iter()
        .filter_map(|mut err| {
            err.children = strip_empty_errors(err.children);
            if err.constraints.is_empty() && err.children.is_empty() {
                None
            } else {
                Some(err)
            }
        })
        .collect()
}

/// Injectable validator service matching `class-validator`'s `Validator`.
#[derive(Debug, Default, Clone)]
pub struct Validator;

impl Validator {
    pub fn new() -> Self {
        Self
    }

    /// Validates `target` asynchronously against its [`Validatable`] schema.
    pub async fn validate<T: Validatable>(
        &self,
        target: &T,
        options: &ValidatorOptions,
    ) -> Vec<ValidationError> {
        let mut value = serde_json::to_value(target).unwrap_or(Value::Null);
        let schema = T::schema();
        self.validate_value(&schema, &mut value, options).await
    }

    /// Validates `target` and returns `Err(errors)` if any validation failed.
    pub async fn validate_or_reject<T: Validatable>(
        &self,
        target: &T,
        options: &ValidatorOptions,
    ) -> Result<(), Vec<ValidationError>> {
        let errors = self.validate(target, options).await;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Validates `target` synchronously (skipping async constraints).
    pub fn validate_sync<T: Validatable>(
        &self,
        target: &T,
        options: &ValidatorOptions,
    ) -> Vec<ValidationError> {
        let mut value = serde_json::to_value(target).unwrap_or(Value::Null);
        let schema = T::schema();
        self.validate_value_sync(&schema, &mut value, options)
    }

    /// Validates a mutable JSON [`Value`] asynchronously against `schema` (supporting `whitelist` stripping).
    pub async fn validate_value(
        &self,
        schema: &ValidationSchema,
        value: &mut Value,
        options: &ValidatorOptions,
    ) -> Vec<ValidationError> {
        ValidationExecutor::new(options, false)
            .execute_async(schema, value)
            .await
    }

    /// Validates a mutable JSON [`Value`] synchronously against `schema`.
    pub fn validate_value_sync(
        &self,
        schema: &ValidationSchema,
        value: &mut Value,
        options: &ValidatorOptions,
    ) -> Vec<ValidationError> {
        ValidationExecutor::new(options, true).execute_sync(schema, value)
    }
}

impl Injectable for Validator {
    fn inject(
        _module_ref: ModuleRef,
        _context_id: ContextId,
    ) -> BoxFuture<'static, Result<Self, CoreError>> {
        Box::pin(async move { Ok(Self::new()) })
    }
}

/// Module that registers [`Validator`] as a global provider.
pub struct ValidationModule;

impl VantaModule for ValidationModule {
    fn register() -> ModuleDefinition {
        ModuleBuilder::for_module::<Self>()
            .global()
            .provider::<Validator>()
            .export::<Validator>()
            .build()
    }
}

/// Shortcut function mirroring `class-validator`'s `validate(object, options)`.
pub async fn validate<T: Validatable>(
    target: &T,
    options: &ValidatorOptions,
) -> Vec<ValidationError> {
    Validator::new().validate(target, options).await
}

/// Shortcut function mirroring `class-validator`'s `validateOrReject(object, options)`.
pub async fn validate_or_reject<T: Validatable>(
    target: &T,
    options: &ValidatorOptions,
) -> Result<(), Vec<ValidationError>> {
    Validator::new().validate_or_reject(target, options).await
}

/// Shortcut function mirroring `class-validator`'s `validateSync(object, options)`.
pub fn validate_sync<T: Validatable>(
    target: &T,
    options: &ValidatorOptions,
) -> Vec<ValidationError> {
    Validator::new().validate_sync(target, options)
}
