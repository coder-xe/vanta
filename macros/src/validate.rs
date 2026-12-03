use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Attribute, Data, DeriveInput, Expr, Fields, GenericArgument, PathArguments, Token, Type,
    bracketed,
    meta::ParseNestedMeta,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

struct BracketedStrings(Vec<String>);

impl Parse for BracketedStrings {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let content;
        bracketed!(content in input);
        let items = Punctuated::<syn::LitStr, Token![,]>::parse_terminated(&content)?;
        Ok(Self(items.into_iter().map(|s| s.value()).collect()))
    }
}

#[derive(Default)]
struct RuleOptionsTokens {
    each: bool,
    message: Option<Expr>,
    groups: Vec<String>,
    always: Option<bool>,
}

impl RuleOptionsTokens {
    fn to_tokens(&self) -> TokenStream {
        let mut ts = quote!(::vanta::validation::ValidationOptions::default());
        if self.each {
            ts = quote!(#ts.with_each(true));
        }
        if let Some(msg) = &self.message {
            ts = quote!(#ts.with_message(#msg));
        }
        if !self.groups.is_empty() {
            let g = &self.groups;
            ts = quote!(#ts.with_groups([#(#g),*]));
        }
        if let Some(always) = self.always {
            ts = quote!(#ts.with_always(#always));
        }
        ts
    }
}

enum ParsedItem {
    OptionEach,
    OptionMessage(Expr),
    OptionGroups(Vec<String>),
    OptionAlways(bool),
    Rule(RuleSpec),
}

enum RuleSpec {
    Allow,
    IsDefined,
    IsOptional,
    ValidateIf(Expr),
    ValidateNested(Type),
    Custom(Expr),
    CustomAsync(Expr),
    BuiltIn {
        name: &'static str,
        constraints: TokenStream,
        default_msg: &'static str,
        check: TokenStream,
        per_rule_opts: RuleOptionsTokens,
    },
}

pub fn expand_derive_validate(input: DeriveInput) -> syn::Result<TokenStream> {
    let struct_ident = &input.ident;
    let struct_name = struct_ident.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(named) => &named.named,
            _ => {
                return Err(syn::Error::new_spanned(
                    &input,
                    "#[derive(Validate)] only supports structs with named fields",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new_spanned(
                &input,
                "#[derive(Validate)] is only supported on structs",
            ));
        }
    };

    let mut rule_pushes = Vec::new();
    for field in fields {
        let field_ident = field.ident.as_ref().expect("named field");
        let prop_name = field_ident.to_string();
        let field_ty = &field.ty;

        for attr in &field.attrs {
            if !attr.path().is_ident("validate") {
                continue;
            }
            let items = parse_validate_attr(attr, field_ty)?;
            let mut shared_opts = RuleOptionsTokens::default();
            let mut rules = Vec::new();
            for item in items {
                match item {
                    ParsedItem::OptionEach => shared_opts.each = true,
                    ParsedItem::OptionMessage(m) => shared_opts.message = Some(m),
                    ParsedItem::OptionGroups(g) => shared_opts.groups = g,
                    ParsedItem::OptionAlways(a) => shared_opts.always = Some(a),
                    ParsedItem::Rule(r) => rules.push(r),
                }
            }

            let shared_opts_ts = shared_opts.to_tokens();
            for rule in rules {
                let push_ts = emit_rule_push(&prop_name, rule, &shared_opts_ts);
                rule_pushes.push(push_ts);
            }
        }
    }

    Ok(quote! {
        impl #impl_generics ::vanta::validation::Validatable for #struct_ident #ty_generics #where_clause {
            fn schema() -> ::vanta::validation::ValidationSchema {
                let mut schema = ::vanta::validation::ValidationSchema::new(#struct_name);
                #(#rule_pushes)*
                schema
            }
        }
    })
}

fn emit_rule_push(prop_name: &str, rule: RuleSpec, shared_opts: &TokenStream) -> TokenStream {
    match rule {
        RuleSpec::Allow => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(::vanta::validation::RuleKind::Allow, #shared_opts),
            );
        },
        RuleSpec::IsDefined => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(::vanta::validation::RuleKind::IsDefined, #shared_opts),
            );
        },
        RuleSpec::IsOptional => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(::vanta::validation::RuleKind::IsOptional, #shared_opts),
            );
        },
        RuleSpec::ValidateIf(pred) => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(
                    ::vanta::validation::RuleKind::ValidateIf(::std::sync::Arc::new(#pred)),
                    #shared_opts,
                ),
            );
        },
        RuleSpec::ValidateNested(inner_ty) => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(
                    ::vanta::validation::RuleKind::ValidateNested(::std::sync::Arc::new(
                        <#inner_ty as ::vanta::validation::Validatable>::schema,
                    )),
                    #shared_opts,
                ),
            );
        },
        RuleSpec::Custom(expr) => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(
                    ::vanta::validation::RuleKind::Custom(::std::sync::Arc::new(#expr)),
                    #shared_opts,
                ),
            );
        },
        RuleSpec::CustomAsync(expr) => quote! {
            schema.push_rule(
                #prop_name,
                ::vanta::validation::PropertyRule::new(
                    ::vanta::validation::RuleKind::AsyncCustom(::std::sync::Arc::new(#expr)),
                    #shared_opts,
                ),
            );
        },
        RuleSpec::BuiltIn {
            name,
            constraints,
            default_msg,
            check,
            per_rule_opts,
        } => {
            let opts_ts = if per_rule_opts.each
                || per_rule_opts.message.is_some()
                || !per_rule_opts.groups.is_empty()
                || per_rule_opts.always.is_some()
            {
                per_rule_opts.to_tokens()
            } else if name.starts_with("array") {
                quote!(#shared_opts.with_each(false))
            } else {
                shared_opts.clone()
            };
            quote! {
                schema.push_rule(
                    #prop_name,
                    ::vanta::validation::PropertyRule::sync(
                        #name,
                        #constraints,
                        #default_msg,
                        #opts_ts,
                        #check,
                    ),
                );
            }
        }
    }
}

fn parse_validate_attr(attr: &Attribute, field_ty: &Type) -> syn::Result<Vec<ParsedItem>> {
    let mut items = Vec::new();
    attr.parse_nested_meta(|meta| {
        let ident = meta
            .path
            .get_ident()
            .map(ToString::to_string)
            .ok_or_else(|| meta.error("expected validation rule identifier"))?;

        match ident.as_str() {
            "each" => {
                if meta.input.peek(Token![=]) {
                    let b: syn::LitBool = meta.value()?.parse()?;
                    if b.value {
                        items.push(ParsedItem::OptionEach);
                    }
                } else {
                    items.push(ParsedItem::OptionEach);
                }
            }
            "message" => {
                let expr: Expr = meta.value()?.parse()?;
                items.push(ParsedItem::OptionMessage(expr));
            }
            "groups" => {
                let BracketedStrings(g) = meta.value()?.parse()?;
                items.push(ParsedItem::OptionGroups(g));
            }
            "always" => {
                let val = if meta.input.peek(Token![=]) {
                    meta.value()?.parse::<syn::LitBool>()?.value
                } else {
                    true
                };
                items.push(ParsedItem::OptionAlways(val));
            }
            "allow" => items.push(ParsedItem::Rule(RuleSpec::Allow)),
            "is_defined" => items.push(ParsedItem::Rule(RuleSpec::IsDefined)),
            "is_optional" => items.push(ParsedItem::Rule(RuleSpec::IsOptional)),
            "validate_if" => {
                let expr: Expr = meta.value()?.parse()?;
                items.push(ParsedItem::Rule(RuleSpec::ValidateIf(expr)));
            }
            "validate_nested" => {
                let inner_ty = unwrap_option_or_vec(field_ty);
                items.push(ParsedItem::Rule(RuleSpec::ValidateNested(inner_ty)));
            }
            "custom" => {
                let expr: Expr = meta.value()?.parse()?;
                items.push(ParsedItem::Rule(RuleSpec::Custom(expr)));
            }
            "custom_async" => {
                let expr: Expr = meta.value()?.parse()?;
                items.push(ParsedItem::Rule(RuleSpec::CustomAsync(expr)));
            }
            _ => {
                let rule = parse_builtin_rule(&ident, &meta)?;
                items.push(ParsedItem::Rule(rule));
            }
        }
        Ok(())
    })?;
    Ok(items)
}

fn parse_builtin_rule(name: &str, meta: &ParseNestedMeta<'_>) -> syn::Result<RuleSpec> {
    let mut per_rule_opts = RuleOptionsTokens::default();
    let mut min_opt: Option<Expr> = None;
    let mut max_opt: Option<Expr> = None;
    let mut value_opt: Option<Expr> = None;

    if meta.input.peek(Token![=]) {
        value_opt = Some(meta.value()?.parse()?);
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|inner| {
            let key = inner
                .path
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();
            match key.as_str() {
                "message" => per_rule_opts.message = Some(inner.value()?.parse()?),
                "each" => {
                    per_rule_opts.each = if inner.input.peek(Token![=]) {
                        inner.value()?.parse::<syn::LitBool>()?.value
                    } else {
                        true
                    };
                }
                "groups" => {
                    let BracketedStrings(g) = inner.value()?.parse()?;
                    per_rule_opts.groups = g;
                }
                "always" => {
                    per_rule_opts.always = Some(if inner.input.peek(Token![=]) {
                        inner.value()?.parse::<syn::LitBool>()?.value
                    } else {
                        true
                    });
                }
                "min" => min_opt = Some(inner.value()?.parse()?),
                "max" => max_opt = Some(inner.value()?.parse()?),
                "value" => value_opt = Some(inner.value()?.parse()?),
                _ => return Err(inner.error("unknown validator option")),
            }
            Ok(())
        })?;
    }

    macro_rules! val_rule {
        ($cname:expr, $msg:expr, $fn_name:ident) => {
            RuleSpec::BuiltIn {
                name: $cname,
                constraints: quote!(::std::vec::Vec::new()),
                default_msg: $msg,
                check: quote!(|v| ::vanta::validation::validators::$fn_name(v)),
                per_rule_opts,
            }
        };
    }

    macro_rules! str_rule {
        ($cname:expr, $msg:expr, $fn_name:ident) => {
            RuleSpec::BuiltIn {
                name: $cname,
                constraints: quote!(::std::vec::Vec::new()),
                default_msg: $msg,
                check: quote!(|v| v.as_str().is_some_and(::vanta::validation::validators::$fn_name)),
                per_rule_opts,
            }
        };
    }

    let spec = match name {
        // Common
        "is_empty" => val_rule!("isEmpty", "$property must be empty", is_empty),
        "is_not_empty" => val_rule!("isNotEmpty", "$property should not be empty", is_not_empty),
        "is_latitude" => val_rule!("isLatitude", "$property must be a latitude string or number", is_latitude),
        "is_longitude" => val_rule!("isLongitude", "$property must be a longitude string or number", is_longitude),
        "is_lat_long" => str_rule!("isLatLong", "$property must be a latitude,longitude string", is_lat_long),
        "equals" => {
            let cmp = value_opt.ok_or_else(|| meta.error("equals requires a value"))?;
            RuleSpec::BuiltIn {
                name: "equals",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#cmp)]),
                default_msg: "$property must be equal to $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::equals(v, &::vanta::serde_json::json!(#cmp))),
                per_rule_opts,
            }
        }
        "not_equals" => {
            let cmp = value_opt.ok_or_else(|| meta.error("not_equals requires a value"))?;
            RuleSpec::BuiltIn {
                name: "notEquals",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#cmp)]),
                default_msg: "$property should not be equal to $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::not_equals(v, &::vanta::serde_json::json!(#cmp))),
                per_rule_opts,
            }
        }
        "is_in" => {
            let expr = value_opt.ok_or_else(|| meta.error("is_in requires an array"))?;
            let items = extract_array_elems(&expr)?;
            RuleSpec::BuiltIn {
                name: "isIn",
                constraints: quote!(::std::vec![::vanta::serde_json::json!([#(#items),*])]),
                default_msg: "$property must be one of the following values: $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::is_in(v, &[#(::vanta::serde_json::json!(#items)),*])),
                per_rule_opts,
            }
        }
        "is_not_in" => {
            let expr = value_opt.ok_or_else(|| meta.error("is_not_in requires an array"))?;
            let items = extract_array_elems(&expr)?;
            RuleSpec::BuiltIn {
                name: "isNotIn",
                constraints: quote!(::std::vec![::vanta::serde_json::json!([#(#items),*])]),
                default_msg: "$property should not be one of the following values: $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::is_not_in(v, &[#(::vanta::serde_json::json!(#items)),*])),
                per_rule_opts,
            }
        }

        // TypeChecker
        "is_string" => val_rule!("isString", "$property must be a string", is_string),
        "is_boolean" => val_rule!("isBoolean", "$property must be a boolean value", is_boolean),
        "is_number" => val_rule!("isNumber", "$property must be a number", is_number),
        "is_int" => val_rule!("isInt", "$property must be an integer number", is_int),
        "is_array" => val_rule!("isArray", "$property must be an array", is_array),
        "is_object" => val_rule!("isObject", "$property must be an object", is_object),
        "is_date_string" => str_rule!("isDateString", "$property must be a valid ISO 8601 date string", is_date_string),

        // Number
        "min" => {
            let val = value_opt.ok_or_else(|| meta.error("min requires a numeric value"))?;
            RuleSpec::BuiltIn {
                name: "min",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must not be less than $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::min(v, (#val) as f64)),
                per_rule_opts,
            }
        }
        "max" => {
            let val = value_opt.ok_or_else(|| meta.error("max requires a numeric value"))?;
            RuleSpec::BuiltIn {
                name: "max",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must not be greater than $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::max(v, (#val) as f64)),
                per_rule_opts,
            }
        }
        "is_positive" => val_rule!("isPositive", "$property must be a positive number", is_positive),
        "is_negative" => val_rule!("isNegative", "$property must be a negative number", is_negative),
        "is_divisible_by" => {
            let val = value_opt.ok_or_else(|| meta.error("is_divisible_by requires a number"))?;
            RuleSpec::BuiltIn {
                name: "isDivisibleBy",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must be divisible by $constraint1",
                check: quote!(move |v| ::vanta::validation::validators::is_divisible_by(v, (#val) as f64)),
                per_rule_opts,
            }
        }

        // String
        "min_length" => {
            let val = value_opt.ok_or_else(|| meta.error("min_length requires a number"))?;
            RuleSpec::BuiltIn {
                name: "minLength",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must be longer than or equal to $constraint1 characters",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::min_length(s, #val as usize))),
                per_rule_opts,
            }
        }
        "max_length" => {
            let val = value_opt.ok_or_else(|| meta.error("max_length requires a number"))?;
            RuleSpec::BuiltIn {
                name: "maxLength",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must be shorter than or equal to $constraint1 characters",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::max_length(s, #val as usize))),
                per_rule_opts,
            }
        }
        "length" => {
            let min_v = min_opt.ok_or_else(|| meta.error("length requires min = ..."))?;
            let (constraints_ts, max_expr) = if let Some(max_v) = max_opt {
                (
                    quote!(::std::vec![::vanta::serde_json::json!(#min_v), ::vanta::serde_json::json!(#max_v)]),
                    quote!(::core::option::Option::Some(#max_v as usize)),
                )
            } else {
                (
                    quote!(::std::vec![::vanta::serde_json::json!(#min_v)]),
                    quote!(::core::option::Option::None),
                )
            };
            RuleSpec::BuiltIn {
                name: "isLength",
                constraints: constraints_ts,
                default_msg: "$property must be longer than or equal to $constraint1 characters",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::length(s, #min_v as usize, #max_expr))),
                per_rule_opts,
            }
        }
        "contains" => {
            let seed = value_opt.ok_or_else(|| meta.error("contains requires a string"))?;
            RuleSpec::BuiltIn {
                name: "contains",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#seed)]),
                default_msg: "$property must contain a $constraint1 string",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::contains(s, #seed))),
                per_rule_opts,
            }
        }
        "not_contains" => {
            let seed = value_opt.ok_or_else(|| meta.error("not_contains requires a string"))?;
            RuleSpec::BuiltIn {
                name: "notContains",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#seed)]),
                default_msg: "$property should not contain a $constraint1 string",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::not_contains(s, #seed))),
                per_rule_opts,
            }
        }
        "is_alpha" => str_rule!("isAlpha", "$property must contain only letters (a-zA-Z)", is_alpha),
        "is_alphanumeric" => str_rule!("isAlphanumeric", "$property must contain only letters and numbers", is_alphanumeric),
        "is_ascii" => str_rule!("isAscii", "$property must contain only ASCII characters", is_ascii),
        "is_lowercase" => str_rule!("isLowercase", "$property must be a lowercase string", is_lowercase),
        "is_uppercase" => str_rule!("isUppercase", "$property must be an uppercase string", is_uppercase),
        "is_number_string" => str_rule!("isNumberString", "$property must be a number string", is_number_string),
        "is_boolean_string" => str_rule!("isBooleanString", "$property must be a boolean string", is_boolean_string),
        "is_decimal" => str_rule!("isDecimal", "$property is not a valid decimal number", is_decimal),
        "is_hexadecimal" => str_rule!("isHexadecimal", "$property must be a hexadecimal number", is_hexadecimal),
        "is_octal" => str_rule!("isOctal", "$property must be a valid octal number", is_octal),
        "is_base64" => str_rule!("isBase64", "$property must be base64 encoded", is_base64),
        "is_base32" => str_rule!("isBase32", "$property must be base32 encoded", is_base32),
        "is_base58" => str_rule!("isBase58", "$property must be base58 encoded", is_base58),
        "is_email" => str_rule!("isEmail", "$property must be an email", is_email),
        "is_url" => str_rule!("isUrl", "$property must be a URL address", is_url),
        "is_fqdn" => str_rule!("isFqdn", "$property must be a valid domain name", is_fqdn),
        "is_uuid" => {
            let ver = value_opt
                .map(|v| quote!(::core::option::Option::Some(#v as u8)))
                .unwrap_or_else(|| quote!(::core::option::Option::None));
            RuleSpec::BuiltIn {
                name: "isUuid",
                constraints: quote!(::std::vec::Vec::new()),
                default_msg: "$property must be a UUID",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::is_uuid(s, #ver))),
                per_rule_opts,
            }
        }
        "is_json" => str_rule!("isJson", "$property must be a json string", is_json),
        "is_jwt" => str_rule!("isJwt", "$property must be a jwt string", is_jwt),
        "is_ip" => {
            let ver = value_opt
                .map(|v| quote!(::core::option::Option::Some(#v as u8)))
                .unwrap_or_else(|| quote!(::core::option::Option::None));
            RuleSpec::BuiltIn {
                name: "isIp",
                constraints: quote!(::std::vec::Vec::new()),
                default_msg: "$property must be an ip address",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::is_ip(s, #ver))),
                per_rule_opts,
            }
        }
        "is_port" => val_rule!("isPort", "$property must be a port", is_port),
        "is_mac_address" => str_rule!("isMacAddress", "$property must be a MAC Address", is_mac_address),
        "is_hex_color" => str_rule!("isHexColor", "$property must be a hexadecimal color", is_hex_color),
        "is_rgb_color" => str_rule!("isRgbColor", "$property must be RGB color", is_rgb_color),
        "is_hsl" => str_rule!("isHSL", "$property must be a HSL color", is_hsl),
        "is_semver" => str_rule!("isSemVer", "$property must be a Semantic Versioning Specification", is_semver),
        "is_iso8601" => str_rule!("isIso8601", "$property must be a valid ISO 8601 date string", is_iso8601),
        "is_rfc3339" => str_rule!("isRFC3339", "$property must be RFC 3339 date", is_rfc3339),
        "is_military_time" => str_rule!("isMilitaryTime", "$property must be a valid representation of military time in the format HH:MM", is_military_time),
        "is_credit_card" => str_rule!("isCreditCard", "$property must be a credit card", is_credit_card),
        "is_iban" => str_rule!("isIBAN", "$property must be an IBAN", is_iban),
        "is_ean" => str_rule!("isEAN", "$property must be an EAN (European Article Number)", is_ean),
        "is_isbn" => {
            let ver = value_opt
                .map(|v| quote!(::core::option::Option::Some(#v as u8)))
                .unwrap_or_else(|| quote!(::core::option::Option::None));
            RuleSpec::BuiltIn {
                name: "isIsbn",
                constraints: quote!(::std::vec::Vec::new()),
                default_msg: "$property must be an ISBN",
                check: quote!(move |v| v.as_str().is_some_and(|s| ::vanta::validation::validators::is_isbn(s, #ver))),
                per_rule_opts,
            }
        }
        "is_issn" => str_rule!("isISSN", "$property must be an ISSN", is_issn),
        "is_isin" => str_rule!("isISIN", "$property must be an ISIN (stock/security identifier)", is_isin),
        "is_bic" => str_rule!("isBIC", "$property must be a BIC or SWIFT code", is_bic),
        "is_strong_password" => RuleSpec::BuiltIn {
            name: "isStrongPassword",
            constraints: quote!(::std::vec::Vec::new()),
            default_msg: "$property is not strong enough",
            check: quote!(|v| v.as_str().is_some_and(|s| ::vanta::validation::validators::is_strong_password(s, 8, 1, 1, 1, 1))),
            per_rule_opts,
        },
        "is_mongo_id" => str_rule!("isMongoId", "$property must be a mongodb id", is_mongo_id),
        "is_data_uri" => str_rule!("isDataURI", "$property must be a data uri format", is_data_uri),
        "is_mime_type" => str_rule!("isMimeType", "$property must be MIME type format", is_mime_type),
        "is_phone_number" => str_rule!("isPhoneNumber", "$property must be a valid phone number", is_phone_number),
        "is_postal_code" => str_rule!("isPostalCode", "$property must be a postal code", is_postal_code),
        "is_btc_address" => str_rule!("isBtcAddress", "$property must be a BTC address", is_btc_address),
        "is_ethereum_address" => str_rule!("isEthereumAddress", "$property must be an Ethereum address", is_ethereum_address),
        "is_firebase_push_id" => str_rule!("isFirebasePushId", "$property must be a Firebase Push ID", is_firebase_push_id),
        "is_magnet_uri" => str_rule!("isMagnetURI", "$property must be a magnet uri format", is_magnet_uri),
        "is_iso31661_alpha2" => str_rule!("isISO31661Alpha2", "$property must be a valid ISO31661 Alpha2 code", is_iso31661_alpha2),
        "is_iso31661_alpha3" => str_rule!("isISO31661Alpha3", "$property must be a valid ISO31661 Alpha3 code", is_iso31661_alpha3),
        "is_iso31661_numeric" => str_rule!("isISO31661Numeric", "$property must be a valid ISO31661 Numeric code", is_iso31661_numeric),
        "is_iso4217_currency_code" => str_rule!("isISO4217CurrencyCode", "$property must be a valid ISO4217 currency code", is_iso4217_currency_code),

        // Array
        "array_not_empty" => val_rule!("arrayNotEmpty", "$property should not be empty", array_not_empty),
        "array_min_size" => {
            let val = value_opt.ok_or_else(|| meta.error("array_min_size requires a number"))?;
            RuleSpec::BuiltIn {
                name: "arrayMinSize",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must contain at least $constraint1 elements",
                check: quote!(move |v| ::vanta::validation::validators::array_min_size(v, #val as usize)),
                per_rule_opts,
            }
        }
        "array_max_size" => {
            let val = value_opt.ok_or_else(|| meta.error("array_max_size requires a number"))?;
            RuleSpec::BuiltIn {
                name: "arrayMaxSize",
                constraints: quote!(::std::vec![::vanta::serde_json::json!(#val)]),
                default_msg: "$property must contain no more than $constraint1 elements",
                check: quote!(move |v| ::vanta::validation::validators::array_max_size(v, #val as usize)),
                per_rule_opts,
            }
        }
        "array_unique" => val_rule!("arrayUnique", "All $property's elements must be unique", array_unique),

        // Object
        "is_not_empty_object" => val_rule!("isNotEmptyObject", "$property must be a non-empty object", is_not_empty_object),

        other => {
            return Err(meta.error(format!("unknown validation rule `{other}`")));
        }
    };
    Ok(spec)
}

fn extract_array_elems(expr: &Expr) -> syn::Result<Vec<Expr>> {
    match expr {
        Expr::Array(arr) => Ok(arr.elems.iter().cloned().collect()),
        _ => Err(syn::Error::new_spanned(expr, "expected array literal `[...]`")),
    }
}

fn unwrap_option_or_vec(ty: &Type) -> Type {
    if let Type::Path(tp) = ty
        && let Some(seg) = tp.path.segments.last()
        && (seg.ident == "Option" || seg.ident == "Vec")
        && let PathArguments::AngleBracketed(args) = &seg.arguments
        && let Some(GenericArgument::Type(inner)) = args.args.first()
    {
        return unwrap_option_or_vec(inner);
    }
    ty.clone()
}
