use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Data, DeriveInput, Expr, Fields, GenericArgument, Ident, PathArguments, Token, Type,
    punctuated::Punctuated, spanned::Spanned,
};

pub fn expand_derive_injectable(input: DeriveInput) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let scope_tokens = parse_scope_attr(&input.attrs)?;
    let lifecycle_tokens = parse_hooks_attr(&input.attrs, ident)?;

    let body = match &input.data {
        Data::Struct(data) => build_struct_inject(ident, &data.fields)?,
        _ => {
            return Err(syn::Error::new_spanned(
                &input,
                "#[derive(Injectable)] is only supported on structs",
            ));
        }
    };

    Ok(quote! {
        impl #impl_generics ::vanta::core::Injectable for #ident #ty_generics #where_clause {
            #scope_tokens
            #lifecycle_tokens

            fn inject(
                module_ref: ::vanta::core::ModuleRef,
                context_id: ::vanta::core::ContextId,
            ) -> ::vanta::core::BoxFuture<'static, ::core::result::Result<Self, ::vanta::core::CoreError>> {
                ::std::boxed::Box::pin(async move {
                    #body
                })
            }
        }
    })
}

fn parse_scope_attr(attrs: &[syn::Attribute]) -> syn::Result<TokenStream> {
    for attr in attrs {
        if attr.path().is_ident("scope") {
            let scope_ident: Ident = attr.parse_args()?;
            let variant = match scope_ident.to_string().as_str() {
                "Default" | "Singleton" => quote!(::vanta::core::Scope::Default),
                "Request" => quote!(::vanta::core::Scope::Request),
                "Transient" => quote!(::vanta::core::Scope::Transient),
                other => {
                    return Err(syn::Error::new_spanned(
                        scope_ident,
                        format!("Unknown scope '{other}'; expected Default, Request, or Transient"),
                    ));
                }
            };
            return Ok(quote! {
                fn scope() -> ::vanta::core::Scope {
                    #variant
                }
            });
        }
    }
    Ok(TokenStream::new())
}

fn parse_hooks_attr(attrs: &[syn::Attribute], struct_ident: &Ident) -> syn::Result<TokenStream> {
    let mut chain = Vec::new();
    for attr in attrs {
        if attr.path().is_ident("hooks") {
            let idents = attr.parse_args_with(Punctuated::<Ident, Token![,]>::parse_terminated)?;
            for hook in idents {
                match hook.to_string().as_str() {
                    "on_module_init" => {
                        chain.push(quote!(.with_on_module_init::<#struct_ident>()));
                    }
                    "on_app_bootstrap" | "on_application_bootstrap" => {
                        chain.push(quote!(.with_on_app_bootstrap::<#struct_ident>()));
                    }
                    "on_module_destroy" => {
                        chain.push(quote!(.with_on_module_destroy::<#struct_ident>()));
                    }
                    "before_app_shutdown" | "before_application_shutdown" => {
                        chain.push(quote!(.with_before_app_shutdown::<#struct_ident>()));
                    }
                    "on_app_shutdown" | "on_application_shutdown" => {
                        chain.push(quote!(.with_on_app_shutdown::<#struct_ident>()));
                    }
                    other => {
                        return Err(syn::Error::new_spanned(
                            hook,
                            format!("Unknown lifecycle hook '{other}'"),
                        ));
                    }
                }
            }
        }
    }

    if chain.is_empty() {
        return Ok(TokenStream::new());
    }

    Ok(quote! {
        fn lifecycle() -> ::vanta::core::LifecycleCallbacks {
            ::vanta::core::LifecycleCallbacks::default()
                #(#chain)*
        }
    })
}

fn build_struct_inject(ident: &Ident, fields: &Fields) -> syn::Result<TokenStream> {
    match fields {
        Fields::Unit => Ok(quote!(::core::result::Result::Ok(#ident))),
        Fields::Named(named) => {
            let mut inits = Vec::new();
            for f in &named.named {
                let name = f.ident.as_ref().expect("named field");
                let expr = resolve_field_expr(&f.attrs, &f.ty)?;
                inits.push(quote!(#name: #expr));
            }
            Ok(quote!(::core::result::Result::Ok(#ident { #(#inits),* })))
        }
        Fields::Unnamed(unnamed) => {
            let mut inits = Vec::new();
            for f in &unnamed.unnamed {
                let expr = resolve_field_expr(&f.attrs, &f.ty)?;
                inits.push(expr);
            }
            Ok(quote!(::core::result::Result::Ok(#ident(#(#inits),*))))
        }
    }
}

fn resolve_field_expr(attrs: &[syn::Attribute], ty: &Type) -> syn::Result<TokenStream> {
    for attr in attrs {
        if attr.path().is_ident("inject") {
            let arg: Expr = attr.parse_args()?;
            if let Expr::Path(ep) = &arg {
                if ep.path.is_ident("default") {
                    return Ok(quote!(::core::default::Default::default()));
                }
                if ep.path.is_ident("lazy") {
                    return Ok(quote!(::vanta::core::Lazy::new(
                        module_ref.clone(),
                        context_id
                    )));
                }
            }
            return Ok(quote!(#arg));
        }
    }

    if let Some(inner) = extract_generic_inner(ty, "Lazy") {
        let _ = inner;
        return Ok(quote!(::vanta::core::Lazy::new(
            module_ref.clone(),
            context_id
        )));
    }

    if let Some(inner) = extract_arc_inner(ty) {
        return Ok(quote!(module_ref.resolve::<#inner>(context_id).await?));
    }

    Err(syn::Error::new(
        ty.span(),
        "Injectable fields must be Arc<Dependency>, Lazy<Dependency>, or annotated with #[inject(default)] / #[inject(expr)]",
    ))
}

pub(crate) fn extract_arc_inner(ty: &Type) -> Option<&Type> {
    extract_generic_inner(ty, "Arc")
}

pub(crate) fn extract_generic_inner<'a>(ty: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(tp) = ty else {
        return None;
    };
    let last = tp.path.segments.last()?;
    if last.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn test_extract_generic_inner_variants() {
        let arc_ty: Type = parse_quote!(std::sync::Arc<MyService>);
        assert!(extract_arc_inner(&arc_ty).is_some());

        let lazy_ty: Type = parse_quote!(Lazy<OtherService>);
        assert!(extract_generic_inner(&lazy_ty, "Lazy").is_some());

        let plain_ty: Type = parse_quote!(String);
        assert!(extract_arc_inner(&plain_ty).is_none());
    }

    #[test]
    fn test_derive_injectable_rejects_enum() {
        let input: DeriveInput = parse_quote! {
            enum NotAStruct { A, B }
        };
        assert!(expand_derive_injectable(input).is_err());
    }

    #[test]
    fn test_derive_injectable_rejects_unannotated_plain_field() {
        let input: DeriveInput = parse_quote! {
            struct BadService {
                count: usize,
            }
        };
        let err = expand_derive_injectable(input).unwrap_err();
        assert!(err.to_string().contains("Arc<Dependency>"));
    }
}
