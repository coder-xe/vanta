use serde::{Deserialize, Serialize};
use vanta::prelude::*;

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct CollarDto {
    #[validate(is_string, is_not_empty)]
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct CreateCatDto {
    #[validate(is_string, min_length = 2, max_length = 40)]
    pub name: String,

    #[validate(is_int, min = 0, max = 35)]
    pub age: i32,

    #[validate(is_string, is_not_empty)]
    pub breed: String,

    #[validate(is_optional, is_email(message = "$property ($value) must be a valid email"))]
    pub owner_email: Option<String>,

    #[validate(is_optional, each, is_string, is_not_empty, array_unique)]
    pub tags: Option<Vec<String>>,

    #[validate(is_optional, validate_nested)]
    pub collar: Option<CollarDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct UpdateCatDto {
    #[validate(is_optional, is_string, min_length = 2, max_length = 40)]
    pub name: Option<String>,

    #[validate(is_optional, is_int, min = 0, max = 35)]
    pub age: Option<i32>,

    #[validate(is_optional, is_string, is_not_empty)]
    pub breed: Option<String>,
}
