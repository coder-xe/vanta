//! `class-validator` implementation in Rust for `vanta`.
//!
//! Provides:
//! - [`Validator`], [`ValidationExecutor`], [`ValidationSchema`], [`Validatable`], [`ValidationModule`]
//! - [`ValidationError`], [`ValidatorOptions`], [`ValidationOptions`], [`ValidationArguments`]
//! - [`ValidatorConstraint`] and [`AsyncValidatorConstraint`] for custom sync/async rules
//! - Built-in predicates in [`validators`] (email, URL, UUID, IP, credit card, semver, length, range, arrays, etc.)
//! - `#[derive(Validate)]` procedural macro for declarative DTO validation

pub mod executor;
pub mod types;
pub mod validators;

pub use executor::{
    BodySchemaProbe, HasBodyValidationSchema, NoBodyValidationSchema, PropertyRule, RuleKind,
    Validatable, ValidationExecutor, ValidationModule, ValidationSchema, Validator, validate,
    validate_or_reject, validate_sync,
};
pub use types::{
    AsyncValidatorConstraint, MessageBuilder, ValidationArguments, ValidationError,
    ValidationOptions, ValidationTypes, ValidatorConstraint, ValidatorOptions,
    replace_message_special_tokens,
};
