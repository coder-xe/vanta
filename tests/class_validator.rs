use axum::{Json, body::Body as AxumBody, http::{Request, StatusCode}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tower::ServiceExt;

use vanta::core::BoxFuture;
use vanta::prelude::*;
use vanta::validation::{
    AsyncValidatorConstraint, ValidationArguments, ValidationModule, ValidationSchema,
    ValidatorConstraint, validate, validate_or_reject, validate_sync, validators,
};

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
struct AddressDto {
    #[validate(is_string, is_not_empty, min_length = 3)]
    city: String,
    #[validate(is_postal_code)]
    zip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
struct CreateUserDto {
    #[validate(is_string, min_length = 2, max_length = 30)]
    name: String,

    #[validate(is_email(message = "$property ($value) is not a valid email on $target"))]
    email: String,

    #[validate(is_int, min = 18, max = 120)]
    age: i32,

    #[validate(is_optional, is_url)]
    website: Option<String>,

    #[validate(each, is_string, is_not_empty)]
    #[validate(array_min_size = 1, array_unique)]
    roles: Vec<String>,

    #[validate(validate_nested)]
    address: AddressDto,

    #[validate(allow)]
    note: Option<String>,
}

struct NoForbiddenWord;

impl ValidatorConstraint for NoForbiddenWord {
    fn name(&self) -> &str {
        "noForbiddenWord"
    }

    fn validate(&self, value: &Value, _args: &ValidationArguments) -> bool {
        value.as_str().is_some_and(|s| !s.contains("forbidden"))
    }

    fn default_message(&self, args: &ValidationArguments) -> String {
        format!("{} contains a forbidden word", args.property)
    }
}

struct AsyncUniqueCheck;

impl AsyncValidatorConstraint for AsyncUniqueCheck {
    fn name(&self) -> &str {
        "asyncUnique"
    }

    fn validate<'a>(
        &'a self,
        value: &'a Value,
        _args: &'a ValidationArguments,
    ) -> BoxFuture<'a, bool> {
        Box::pin(async move { value.as_str() != Some("taken") })
    }

    fn default_message(&self, args: &ValidationArguments) -> String {
        format!("{} is already taken", args.property)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
struct CustomAndGroupDto {
    #[validate(custom = NoForbiddenWord, custom_async = AsyncUniqueCheck)]
    username: String,

    #[validate(min_length = 5, groups = ["admin"])]
    admin_code: String,

    #[validate(is_not_empty, always)]
    always_field: String,

    #[validate(validate_if = |obj, _| obj.get("require_reason").and_then(Value::as_bool) == Some(true), is_not_empty)]
    reason: String,

    #[validate(allow)]
    require_reason: bool,
}

#[tokio::test]
async fn valid_dto_passes_validation() {
    let dto = CreateUserDto {
        name: "Alice".into(),
        email: "alice@example.com".into(),
        age: 25,
        website: None,
        roles: vec!["admin".into(), "editor".into()],
        address: AddressDto {
            city: "Berlin".into(),
            zip: "10115".into(),
        },
        note: Some("ok".into()),
    };

    assert!(validate(&dto, &ValidatorOptions::default()).await.is_empty());
    assert!(validate_or_reject(&dto, &ValidatorOptions::default()).await.is_ok());
}

#[tokio::test]
async fn invalid_dto_reports_nested_and_formatted_errors() {
    let dto = CreateUserDto {
        name: "A".into(),
        email: "not-an-email".into(),
        age: 12,
        website: Some("not a url".into()),
        roles: vec!["dup".into(), "dup".into()],
        address: AddressDto {
            city: "NY".into(),
            zip: "bad zip !!! @@@ ###".into(),
        },
        note: None,
    };

    let errors = validate(&dto, &ValidatorOptions::default()).await;
    assert!(!errors.is_empty());

    let email_err = errors.iter().find(|e| e.property == "email").unwrap();
    assert_eq!(
        email_err.constraints.get("isEmail").map(String::as_str),
        Some("email (not-an-email) is not a valid email on CreateUserDto")
    );

    let age_err = errors.iter().find(|e| e.property == "age").unwrap();
    assert_eq!(
        age_err.constraints.get("min").map(String::as_str),
        Some("age must not be less than 18")
    );

    let roles_err = errors.iter().find(|e| e.property == "roles").unwrap();
    assert!(roles_err.constraints.contains_key("arrayUnique"));

    let addr_err = errors.iter().find(|e| e.property == "address").unwrap();
    assert!(addr_err.children.iter().any(|c| c.property == "city"));
    assert!(addr_err.to_string().contains("address.city"));
}

#[tokio::test]
async fn custom_async_groups_and_conditional_validation() {
    let dto = CustomAndGroupDto {
        username: "taken".into(),
        admin_code: "123".into(),
        always_field: "".into(),
        require_reason: false,
        reason: "".into(),
    };

    // Sync ignores AsyncUniqueCheck, and with group "user" ignores admin_code
    let sync_opts = ValidatorOptions {
        groups: vec!["user".into()],
        ..Default::default()
    };
    let sync_errs = validate_sync(&dto, &sync_opts);
    assert!(sync_errs.iter().all(|e| e.property != "username"));
    assert!(sync_errs.iter().all(|e| e.property != "admin_code"));
    assert!(sync_errs.iter().any(|e| e.property == "always_field"));

    // Sync with default options still skips AsyncUniqueCheck; async catches it
    let sync_default_errs = validate_sync(&dto, &ValidatorOptions::default());
    assert!(sync_default_errs.iter().all(|e| e.property != "username"));

    let async_errs = validate(&dto, &ValidatorOptions::default()).await;
    assert!(async_errs.iter().any(|e| e.property == "username" && e.constraints.contains_key("asyncUnique")));
    assert!(async_errs.iter().any(|e| e.property == "admin_code"));

    // Group "admin" runs admin_code and always_field, skipping non-admin fields
    let admin_opts = ValidatorOptions {
        groups: vec!["admin".into()],
        ..Default::default()
    };
    let admin_errs = validate(&dto, &admin_opts).await;
    assert!(admin_errs.iter().any(|e| e.property == "admin_code"));
    assert!(admin_errs.iter().any(|e| e.property == "always_field"));
    assert!(admin_errs.iter().all(|e| e.property != "username"));

    // Conditional validate_if triggers when require_reason == true
    let dto_cond = CustomAndGroupDto {
        username: "ok_user".into(),
        admin_code: "12345".into(),
        always_field: "present".into(),
        require_reason: true,
        reason: "".into(),
    };
    let cond_errs = validate(&dto_cond, &ValidatorOptions::default()).await;
    assert!(cond_errs.iter().any(|e| e.property == "reason"));
}

#[tokio::test]
async fn whitelist_and_forbid_non_whitelisted_and_unknown_values() {
    let validator = Validator::new();
    let schema = CreateUserDto::schema();

    let mut payload = json!({
        "name": "Alice",
        "email": "alice@example.com",
        "age": 25,
        "roles": ["user"],
        "address": { "city": "Paris", "zip": "75001" },
        "extra_hack": "drop table"
    });

    // Strip non-whitelisted
    let errs = validator
        .validate_value(
            &schema,
            &mut payload,
            &ValidatorOptions {
                whitelist: true,
                ..Default::default()
            },
        )
        .await;
    assert!(errs.is_empty());
    assert!(payload.get("extra_hack").is_none());

    // Forbid non-whitelisted
    let mut payload2 = json!({
        "name": "Alice",
        "email": "alice@example.com",
        "age": 25,
        "roles": ["user"],
        "address": { "city": "Paris", "zip": "75001" },
        "extra_hack": "drop table"
    });
    let errs2 = validator
        .validate_value(
            &schema,
            &mut payload2,
            &ValidatorOptions {
                whitelist: true,
                forbid_non_whitelisted: true,
                ..Default::default()
            },
        )
        .await;
    assert!(errs2.iter().any(|e| e.property == "extra_hack"));

    // Unknown schema fails by default
    let empty_schema = ValidationSchema::new("Empty");
    let mut empty_val = json!({});
    let unknown_errs = validator
        .validate_value(&empty_schema, &mut empty_val, &ValidatorOptions::default())
        .await;
    assert!(unknown_errs.iter().any(|e| e.constraints.contains_key("unknownValue")));
}

#[test]
fn builtin_validators_cover_formats_and_checksums() {
    assert!(validators::is_email("user+tag@sub.example.com"));
    assert!(!validators::is_email("bad@@example.com"));

    assert!(validators::is_url("https://example.com:8443/path?a=1"));
    assert!(!validators::is_url("ftp://example.com"));

    assert!(validators::is_uuid("550e8400-e29b-41d4-a716-446655440000", Some(4)));
    assert!(!validators::is_uuid("not-a-uuid", None));

    assert!(validators::is_ip("127.0.0.1", Some(4)));
    assert!(validators::is_ip("::1", Some(6)));
    assert!(!validators::is_ip("127.0.0.1", Some(6)));

    assert!(validators::is_semver("1.2.3-alpha.1+build.42"));
    assert!(!validators::is_semver("01.2.3"));

    assert!(validators::is_iso8601("2026-12-03T12:30:00Z"));
    assert!(validators::is_credit_card("4111 1111 1111 1111"));
    assert!(!validators::is_credit_card("4111 1111 1111 1112"));

    assert!(validators::is_iban("DE89 3704 0044 0532 0130 00"));
    assert!(!validators::is_iban("DE00 3704 0044 0532 0130 00"));

    assert!(validators::is_ean("4006381333931"));
    assert!(validators::is_isbn("978-0-306-40615-7", Some(13)));
    assert!(validators::is_strong_password("Str0ng!Pass", 8, 1, 1, 1, 1));
    assert!(!validators::is_strong_password("weak", 8, 1, 1, 1, 1));
}

#[tokio::test]
async fn validation_pipe_works_globally_with_derive_validate() {
    #[derive(Debug, Deserialize, Serialize, Validate)]
    struct CatDto {
        #[validate(is_string, min_length = 2)]
        name: String,
        #[validate(is_int, min = 0)]
        age: i32,
    }

    #[controller("/cats")]
    struct CatsCtrl;

    #[routes]
    impl CatsCtrl {
        #[post("/")]
        async fn create(&self, #[body] dto: CatDto) -> Json<CatDto> {
            Json(dto)
        }
    }

    #[module(imports = [ValidationModule], controllers = [CatsCtrl])]
    struct AppModule;

    let mut app = VantaFactory::create::<AppModule>().await.unwrap();
    app.use_global_pipe(
        ValidationPipe::new()
            .for_dto::<CatDto>()
            .whitelist(["name", "age"])
            .forbid_non_whitelisted(),
    );

    let router = app.into_router().await.unwrap();

    // Invalid body -> 400 Bad Request
    let bad_req = Request::builder()
        .method("POST")
        .uri("/cats")
        .header("content-type", "application/json")
        .body(AxumBody::from(r#"{"name":"A","age":-1,"extra":true}"#))
        .unwrap();
    let bad_res = router.clone().oneshot(bad_req).await.unwrap();
    assert_eq!(bad_res.status(), StatusCode::BAD_REQUEST);

    // Valid body -> 200 OK
    let ok_req = Request::builder()
        .method("POST")
        .uri("/cats")
        .header("content-type", "application/json")
        .body(AxumBody::from(r#"{"name":"Milo","age":3}"#))
        .unwrap();
    let ok_res = router.oneshot(ok_req).await.unwrap();
    assert_eq!(ok_res.status(), StatusCode::OK);
}
