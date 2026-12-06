use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, LitStr, Token};

#[derive(Default)]
pub struct SwaggerMeta {
    pub tags: Vec<String>,
    pub operation: Option<OperationMeta>,
    pub responses: Vec<ResponseMeta>,
    pub parameters: Vec<ParamMeta>,
    pub body: Option<BodyMeta>,
    pub security: Vec<String>,
    pub exclude: bool,
}

pub struct OperationMeta {
    pub summary: Option<String>,
    pub description: Option<String>,
    pub operation_id: Option<String>,
    pub deprecated: Option<bool>,
}

pub struct ResponseMeta {
    pub status: u16,
    pub description: String,
}

pub struct ParamMeta {
    pub location: &'static str,
    pub name: String,
    pub description: Option<String>,
    pub required: bool,
}

pub struct BodyMeta {
    pub description: Option<String>,
    pub required: bool,
}

struct KeyValue {
    key: syn::Ident,
    _eq: Token![=],
    value: Expr,
}

impl Parse for KeyValue {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        Ok(Self {
            key: input.parse()?,
            _eq: input.parse()?,
            value: input.parse()?,
        })
    }
}

fn parse_kv_list(attr: &Attribute) -> syn::Result<Vec<(String, Expr)>> {
    let args: Punctuated<KeyValue, Token![,]> =
        attr.parse_args_with(Punctuated::parse_terminated)?;
    Ok(args
        .into_iter()
        .map(|kv| (kv.key.to_string(), kv.value))
        .collect())
}

fn expr_to_string(expr: &Expr) -> syn::Result<String> {
    if let Expr::Lit(lit) = expr
        && let syn::Lit::Str(s) = &lit.lit
    {
        return Ok(s.value());
    }
    Err(syn::Error::new_spanned(expr, "expected string literal"))
}

fn expr_to_bool(expr: &Expr) -> syn::Result<bool> {
    if let Expr::Lit(lit) = expr
        && let syn::Lit::Bool(b) = &lit.lit
    {
        return Ok(b.value());
    }
    Err(syn::Error::new_spanned(expr, "expected boolean literal"))
}

fn expr_to_u16(expr: &Expr) -> syn::Result<u16> {
    if let Expr::Lit(lit) = expr
        && let syn::Lit::Int(i) = &lit.lit
    {
        return i.base10_parse::<u16>();
    }
    Err(syn::Error::new_spanned(expr, "expected integer literal"))
}

impl SwaggerMeta {
    pub fn take_from_attrs(attrs: &mut Vec<Attribute>) -> syn::Result<Self> {
        let mut meta = Self::default();
        let mut kept = Vec::with_capacity(attrs.len());

        for attr in attrs.drain(..) {
            if attr.path().is_ident("api_tags") {
                let args: Punctuated<LitStr, Token![,]> =
                    attr.parse_args_with(Punctuated::parse_terminated)?;
                for lit in args {
                    meta.tags.push(lit.value());
                }
            } else if attr.path().is_ident("api_operation") {
                let kvs = parse_kv_list(&attr)?;
                let mut op = OperationMeta {
                    summary: None,
                    description: None,
                    operation_id: None,
                    deprecated: None,
                };
                for (k, v) in kvs {
                    match k.as_str() {
                        "summary" => op.summary = Some(expr_to_string(&v)?),
                        "description" => op.description = Some(expr_to_string(&v)?),
                        "operation_id" => op.operation_id = Some(expr_to_string(&v)?),
                        "deprecated" => op.deprecated = Some(expr_to_bool(&v)?),
                        other => {
                            return Err(syn::Error::new_spanned(
                                &attr,
                                format!("unknown api_operation key `{other}`"),
                            ));
                        }
                    }
                }
                meta.operation = Some(op);
            } else if attr.path().is_ident("api_response") {
                let kvs = parse_kv_list(&attr)?;
                let mut status: Option<u16> = None;
                let mut description = String::new();
                for (k, v) in kvs {
                    match k.as_str() {
                        "status" => status = Some(expr_to_u16(&v)?),
                        "description" => description = expr_to_string(&v)?,
                        other => {
                            return Err(syn::Error::new_spanned(
                                &attr,
                                format!("unknown api_response key `{other}`"),
                            ));
                        }
                    }
                }
                let status = status.ok_or_else(|| {
                    syn::Error::new_spanned(&attr, "api_response requires `status = ...`")
                })?;
                meta.responses.push(ResponseMeta {
                    status,
                    description,
                });
            } else if attr.path().is_ident("api_param")
                || attr.path().is_ident("api_query")
                || attr.path().is_ident("api_header")
            {
                let location = if attr.path().is_ident("api_param") {
                    "path"
                } else if attr.path().is_ident("api_query") {
                    "query"
                } else {
                    "header"
                };
                let kvs = parse_kv_list(&attr)?;
                let mut name: Option<String> = None;
                let mut description: Option<String> = None;
                let mut required = location == "path";
                for (k, v) in kvs {
                    match k.as_str() {
                        "name" => name = Some(expr_to_string(&v)?),
                        "description" => description = Some(expr_to_string(&v)?),
                        "required" => required = expr_to_bool(&v)?,
                        other => {
                            return Err(syn::Error::new_spanned(
                                &attr,
                                format!("unknown parameter key `{other}`"),
                            ));
                        }
                    }
                }
                let name = name.ok_or_else(|| {
                    syn::Error::new_spanned(&attr, "parameter decorator requires `name = ...`")
                })?;
                meta.parameters.push(ParamMeta {
                    location,
                    name,
                    description,
                    required,
                });
            } else if attr.path().is_ident("api_body") {
                let kvs = parse_kv_list(&attr)?;
                let mut description: Option<String> = None;
                let mut required = true;
                for (k, v) in kvs {
                    match k.as_str() {
                        "description" => description = Some(expr_to_string(&v)?),
                        "required" => required = expr_to_bool(&v)?,
                        other => {
                            return Err(syn::Error::new_spanned(
                                &attr,
                                format!("unknown api_body key `{other}`"),
                            ));
                        }
                    }
                }
                meta.body = Some(BodyMeta {
                    description,
                    required,
                });
            } else if attr.path().is_ident("api_bearer_auth") {
                let scheme = if matches!(attr.meta, syn::Meta::Path(_)) {
                    "bearer".to_string()
                } else {
                    attr.parse_args::<LitStr>()?.value()
                };
                meta.security.push(scheme);
            } else if attr.path().is_ident("api_basic_auth") {
                let scheme = if matches!(attr.meta, syn::Meta::Path(_)) {
                    "basic".to_string()
                } else {
                    attr.parse_args::<LitStr>()?.value()
                };
                meta.security.push(scheme);
            } else if attr.path().is_ident("api_security") {
                let scheme = attr.parse_args::<LitStr>()?.value();
                meta.security.push(scheme);
            } else if attr.path().is_ident("api_exclude_endpoint")
                || attr.path().is_ident("api_exclude_controller")
            {
                meta.exclude = true;
            } else {
                kept.push(attr);
            }
        }

        *attrs = kept;
        Ok(meta)
    }

    pub fn to_entries(&self) -> Vec<(&'static str, TokenStream)> {
        let mut entries = Vec::new();

        if self.exclude {
            entries.push(("swagger_exclude", quote!(::vanta::serde_json::json!(true))));
        }

        if !self.tags.is_empty() {
            let tags = &self.tags;
            entries.push((
                "swagger_tags",
                quote!(::vanta::serde_json::json!([#(#tags),*])),
            ));
        }

        if !self.security.is_empty() {
            let sec = &self.security;
            entries.push((
                "swagger_security",
                quote!(::vanta::serde_json::json!([#(#sec),*])),
            ));
        }

        if let Some(op) = &self.operation {
            let summary = match &op.summary {
                Some(s) => quote!(::vanta::serde_json::Value::String(::std::string::String::from(#s))),
                None => quote!(::vanta::serde_json::Value::Null),
            };
            let description = match &op.description {
                Some(s) => quote!(::vanta::serde_json::Value::String(::std::string::String::from(#s))),
                None => quote!(::vanta::serde_json::Value::Null),
            };
            let operation_id = match &op.operation_id {
                Some(s) => quote!(::vanta::serde_json::Value::String(::std::string::String::from(#s))),
                None => quote!(::vanta::serde_json::Value::Null),
            };
            let deprecated = match op.deprecated {
                Some(b) => quote!(::vanta::serde_json::Value::Bool(#b)),
                None => quote!(::vanta::serde_json::Value::Null),
            };
            entries.push((
                "swagger_operation",
                quote!(::vanta::serde_json::json!({
                    "summary": #summary,
                    "description": #description,
                    "operationId": #operation_id,
                    "deprecated": #deprecated,
                })),
            ));
        }

        if !self.responses.is_empty() {
            let resps = self.responses.iter().map(|r| {
                let status = r.status.to_string();
                let desc = &r.description;
                quote!(::vanta::serde_json::json!({
                    "status": #status,
                    "description": #desc,
                }))
            });
            entries.push((
                "swagger_responses",
                quote!(::vanta::serde_json::json!([#(#resps),*])),
            ));
        }

        if !self.parameters.is_empty() {
            let params = self.parameters.iter().map(|p| {
                let loc = p.location;
                let name = &p.name;
                let required = p.required;
                let desc = match &p.description {
                    Some(s) => quote!(::vanta::serde_json::Value::String(::std::string::String::from(#s))),
                    None => quote!(::vanta::serde_json::Value::Null),
                };
                quote!(::vanta::serde_json::json!({
                    "in": #loc,
                    "name": #name,
                    "required": #required,
                    "description": #desc,
                }))
            });
            entries.push((
                "swagger_parameters",
                quote!(::vanta::serde_json::json!([#(#params),*])),
            ));
        }

        if let Some(body) = &self.body {
            let required = body.required;
            let desc = match &body.description {
                Some(s) => quote!(::vanta::serde_json::Value::String(::std::string::String::from(#s))),
                None => quote!(::vanta::serde_json::Value::Null),
            };
            entries.push((
                "swagger_body",
                quote!(::vanta::serde_json::json!({
                    "required": #required,
                    "description": #desc,
                })),
            ));
        }

        entries
    }
}
