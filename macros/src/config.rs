use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Expr, Fields, Lit, Meta};

pub fn expand_config(attr: TokenStream, input: DeriveInput) -> syn::Result<TokenStream> {
    let struct_name = &input.ident;
    let prefix = parse_prefix(attr)?;

    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(named) => &named.named,
            _ => {
                return Err(syn::Error::new_spanned(
                    &input,
                    "#[config] only supports structs with named fields",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new_spanned(
                &input,
                "#[config] only supports structs",
            ));
        }
    };

    let mut field_inits = Vec::new();
    for field in fields {
        let field_ident = field.ident.as_ref().expect("named field");
        let mut env_key = if prefix.is_empty() {
            field_ident.to_string().to_ascii_uppercase()
        } else {
            format!(
                "{}_{}",
                prefix.trim_end_matches('_').to_ascii_uppercase(),
                field_ident.to_string().to_ascii_uppercase()
            )
        };
        let mut default_expr: Option<Expr> = None;

        for attr in &field.attrs {
            if !attr.path().is_ident("config") {
                continue;
            }
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("env") {
                    let val: Lit = meta.value()?.parse()?;
                    if let Lit::Str(s) = val {
                        env_key = s.value();
                    }
                    Ok(())
                } else if meta.path.is_ident("default") {
                    let expr: Expr = meta.value()?.parse()?;
                    default_expr = Some(expr);
                    Ok(())
                } else {
                    Err(meta.error("unsupported #[config(...)] attribute"))
                }
            })?;
        }

        let is_option = is_option_type(&field.ty);
        let init = if is_option {
            quote! {
                #field_ident: service.get_optional(#env_key)?
            }
        } else if let Some(default_val) = default_expr {
            quote! {
                #field_ident: match service.get_optional(#env_key)? {
                    Some(v) => v,
                    None => #default_val.into(),
                }
            }
        } else {
            quote! {
                #field_ident: service.get_parsed(#env_key)?
            }
        };
        field_inits.push(init);
    }

    let cleaned_input = strip_config_attrs(input.clone());

    Ok(quote! {
        #cleaned_input

        impl ::vanta::config::Config for #struct_name {
            fn prefix() -> &'static str {
                #prefix
            }

            fn from_env(service: &::vanta::config::ConfigService) -> Result<Self, ::vanta::config::ConfigError> {
                Ok(Self {
                    #(#field_inits),*
                })
            }
        }
    })
}

fn parse_prefix(attr: TokenStream) -> syn::Result<String> {
    if attr.is_empty() {
        return Ok(String::new());
    }
    let meta: Meta = syn::parse2(attr)?;
    if let Meta::NameValue(nv) = meta
        && nv.path.is_ident("prefix")
        && let Expr::Lit(expr_lit) = nv.value
        && let Lit::Str(s) = expr_lit.lit
    {
        return Ok(s.value());
    }
    Err(syn::Error::new(
        proc_macro2::Span::call_site(),
        "expected #[config(prefix = \"...\")]",
    ))
}

fn is_option_type(ty: &syn::Type) -> bool {
    if let syn::Type::Path(type_path) = ty
        && let Some(seg) = type_path.path.segments.last()
    {
        return seg.ident == "Option";
    }
    false
}

fn strip_config_attrs(mut input: DeriveInput) -> DeriveInput {
    if let Data::Struct(ref mut data) = input.data
        && let Fields::Named(ref mut named) = data.fields
    {
        for field in &mut named.named {
            field.attrs.retain(|attr| !attr.path().is_ident("config"));
        }
    }
    input
}
