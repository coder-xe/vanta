use crate::{enhancers::EnhancerSet, injectable::extract_arc_inner};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Attribute, Data, DataStruct, DeriveInput, Fields, FnArg, ImplItem, ImplItemFn, ItemImpl,
    ItemStruct, LitStr, Pat, PatType, Token, Type,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    spanned::Spanned,
};

const ROUTE_ATTRS: &[(&str, &str)] = &[
    ("get", "Get"),
    ("post", "Post"),
    ("put", "Put"),
    ("patch", "Patch"),
    ("delete", "Delete"),
];

const PARAM_ATTRS: &[&str] = &["body", "param", "query", "inject", "ext", "ctx"];

struct MetaArg {
    key: LitStr,
    value: TokenStream,
}

impl Parse for MetaArg {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let key: LitStr = input.parse()?;
        input.parse::<Token![,]>()?;
        let value: TokenStream = input.parse()?;
        Ok(Self { key, value })
    }
}

pub fn expand_controller_struct(
    attr_args: TokenStream,
    mut item: ItemStruct,
) -> syn::Result<TokenStream> {
    let prefix = if attr_args.is_empty() {
        "/".to_string()
    } else {
        syn::parse2::<LitStr>(attr_args)?.value()
    };

    let ctrl_version = take_version_attr(&mut item.attrs)?;
    let ctrl_meta = take_metadata_attrs(&mut item.attrs)?;
    let ctrl_enhancers = EnhancerSet::take_from_attrs(&mut item.attrs)?;
    let ctrl_swagger = crate::swagger::SwaggerMeta::take_from_attrs(&mut item.attrs)?;

    let derive_input = DeriveInput {
        attrs: item.attrs.clone(),
        vis: item.vis.clone(),
        ident: item.ident.clone(),
        generics: item.generics.clone(),
        data: Data::Struct(DataStruct {
            struct_token: item.struct_token,
            fields: item.fields.clone(),
            semi_token: item.semi_token,
        }),
    };

    let injectable_impl = crate::injectable::expand_derive_injectable(derive_input)?;

    item.attrs
        .retain(|attr| !attr.path().is_ident("scope") && !attr.path().is_ident("hooks"));
    if let Fields::Named(ref mut named) = item.fields {
        for field in &mut named.named {
            field.attrs.retain(|attr| !attr.path().is_ident("inject"));
        }
    } else if let Fields::Unnamed(ref mut unnamed) = item.fields {
        for field in &mut unnamed.unnamed {
            field.attrs.retain(|attr| !attr.path().is_ident("inject"));
        }
    }

    let ident = &item.ident;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let version_expr = match ctrl_version {
        Some(v) => quote!(::core::option::Option::Some(#v)),
        None => quote!(::core::option::Option::None),
    };
    let meta_inserts = ctrl_meta.iter().map(|(k, v)| {
        quote!(map.insert(::std::string::String::from(#k), ::vanta::serde_json::json!(#v));)
    });
    let swagger_inserts = ctrl_swagger.to_entries().into_iter().map(|(k, v)| {
        quote!(map.insert(::std::string::String::from(#k), #v);)
    });
    let enhancer_helpers = ctrl_enhancers.to_struct_helper_fns();

    Ok(quote! {
        #item
        #injectable_impl

        impl #impl_generics #ident #ty_generics #where_clause {
            #[doc(hidden)]
            pub const __VANTA_PREFIX: &'static str = #prefix;

            #[doc(hidden)]
            pub fn __vanta_version() -> ::core::option::Option<&'static str> {
                #version_expr
            }

            #[doc(hidden)]
            pub fn __vanta_metadata() -> ::vanta::core::MetadataMap {
                let mut map = ::vanta::core::MetadataMap::new();
                #(#meta_inserts)*
                #(#swagger_inserts)*
                map
            }

            #enhancer_helpers
        }
    })
}

pub fn expand_routes(mut item: ItemImpl) -> syn::Result<TokenStream> {
    let mut route_builders = Vec::new();
    for impl_item in &mut item.items {
        if let ImplItem::Fn(method) = impl_item
            && let Some(route_tokens) = process_route_method(method)?
        {
            route_builders.push(route_tokens);
        }
    }

    let self_ty = &item.self_ty;
    let (impl_generics, _, where_clause) = item.generics.split_for_impl();

    Ok(quote! {
        #item

        impl #impl_generics ::vanta::core::Controller for #self_ty #where_clause {
            fn prefix() -> &'static str {
                Self::__VANTA_PREFIX
            }

            fn version() -> ::core::option::Option<&'static str> {
                Self::__vanta_version()
            }

            fn metadata() -> ::vanta::core::MetadataMap {
                Self::__vanta_metadata()
            }

            fn guard_entries() -> ::std::vec::Vec<::vanta::core::EnhancerEntry<dyn ::vanta::core::CanActivate>> {
                Self::__vanta_guard_entries()
            }

            fn interceptor_entries() -> ::std::vec::Vec<::vanta::core::EnhancerEntry<dyn ::vanta::core::VantaInterceptor>> {
                Self::__vanta_interceptor_entries()
            }

            fn pipe_entries() -> ::std::vec::Vec<::vanta::core::EnhancerEntry<dyn ::vanta::core::PipeTransform>> {
                Self::__vanta_pipe_entries()
            }

            fn filter_entries() -> ::std::vec::Vec<::vanta::core::EnhancerEntry<dyn ::vanta::core::ExceptionFilter>> {
                Self::__vanta_filter_entries()
            }

            fn routes(self: ::std::sync::Arc<Self>) -> ::std::vec::Vec<::vanta::core::RouteDefinition> {
                ::std::vec![
                    #(#route_builders),*
                ]
            }
        }
    })
}

pub fn expand_controller(attr_args: TokenStream, mut item: ItemImpl) -> syn::Result<TokenStream> {
    let prefix = if attr_args.is_empty() {
        "/".to_string()
    } else {
        syn::parse2::<LitStr>(attr_args)?.value()
    };

    let ctrl_version = take_version_attr(&mut item.attrs)?;
    let ctrl_meta = take_metadata_attrs(&mut item.attrs)?;
    let ctrl_enhancers = EnhancerSet::take_from_attrs(&mut item.attrs)?;
    let ctrl_swagger = crate::swagger::SwaggerMeta::take_from_attrs(&mut item.attrs)?;

    let mut route_builders = Vec::new();
    for impl_item in &mut item.items {
        if let ImplItem::Fn(method) = impl_item
            && let Some(route_tokens) = process_route_method(method)?
        {
            route_builders.push(route_tokens);
        }
    }

    let self_ty = &item.self_ty;
    let (impl_generics, _, where_clause) = item.generics.split_for_impl();

    let version_fn = ctrl_version.map(|v| {
        quote! {
            fn version() -> ::core::option::Option<&'static str> {
                ::core::option::Option::Some(#v)
            }
        }
    });

    let metadata_fn = if ctrl_meta.is_empty() {
        TokenStream::new()
    } else {
        let inserts = ctrl_meta.iter().map(|(k, v)| {
            quote!(map.insert(::std::string::String::from(#k), ::vanta::serde_json::json!(#v));)
        });
        quote! {
            fn metadata() -> ::vanta::core::MetadataMap {
                let mut map = ::vanta::core::MetadataMap::new();
                #(#inserts)*
                map
            }
        }
    };

    let enhancer_fns = ctrl_enhancers.to_controller_trait_fns();

    Ok(quote! {
        #item

        impl #impl_generics ::vanta::core::Controller for #self_ty #where_clause {
            fn prefix() -> &'static str {
                #prefix
            }

            #version_fn
            #metadata_fn
            #enhancer_fns

            fn routes(self: ::std::sync::Arc<Self>) -> ::std::vec::Vec<::vanta::core::RouteDefinition> {
                ::std::vec![
                    #(#route_builders),*
                ]
            }
        }
    })
}

fn process_route_method(method: &mut ImplItemFn) -> syn::Result<Option<TokenStream>> {
    let Some((route_idx, variant_name, path)) = find_route_attr(&method.attrs)? else {
        return Ok(None);
    };
    method.attrs.remove(route_idx);

    let route_version = take_version_attr(&mut method.attrs)?;
    let route_meta = take_metadata_attrs(&mut method.attrs)?;
    let route_enhancers = EnhancerSet::take_from_attrs(&mut method.attrs)?;
    let route_swagger = crate::swagger::SwaggerMeta::take_from_attrs(&mut method.attrs)?;

    let (non_consuming_extractions, consuming_stmt, call_args, body_ty) =
        build_param_extractions(&mut method.sig.inputs)?;

    let method_ident = &method.sig.ident;
    let handler_name = method_ident.to_string();
    let variant_ident = format_ident!("{variant_name}");
    let call_expr = if method.sig.asyncness.is_some() {
        quote!(ctrl.#method_ident(#(#call_args),*).await)
    } else {
        quote!(ctrl.#method_ident(#(#call_args),*))
    };

    let version_call = route_version.map(|v| quote!(.version(#v)));
    let meta_calls = route_meta
        .into_iter()
        .map(|(k, v)| quote!(.with_metadata(#k, ::vanta::serde_json::json!(#v))));
    let swagger_calls = route_swagger
        .to_entries()
        .into_iter()
        .map(|(k, v)| quote!(.with_metadata(#k, #v)));
    let enhancer_calls = route_enhancers.to_route_builder_calls();
    let body_schema_call = body_ty.map(|ty| {
        quote! {
            .with_body_schema({
                use ::vanta::validation::{HasBodyValidationSchema as _, NoBodyValidationSchema as _};
                (&::vanta::validation::BodySchemaProbe::<#ty>::new()).vanta_body_schema()
            })
        }
    });

    Ok(Some(quote! {
        {
            let ctrl = ::std::sync::Arc::clone(&self);
            ::vanta::core::RouteDefinition::new(
                ::vanta::core::RouteMethod::#variant_ident,
                #path,
                #handler_name,
                move |ctx: ::vanta::core::RouteContext| {
                    let ctrl = ::std::sync::Arc::clone(&ctrl);
                    async move {
                        #(#non_consuming_extractions)*
                        #consuming_stmt
                        let __res = #call_expr;
                        ::vanta::core::IntoRouteResult::into_route_result(__res)
                    }
                },
            )
            #version_call
            #(#meta_calls)*
            #(#swagger_calls)*
            #body_schema_call
            #enhancer_calls
        }
    }))
}

fn find_route_attr(attrs: &[Attribute]) -> syn::Result<Option<(usize, &'static str, String)>> {
    for (idx, attr) in attrs.iter().enumerate() {
        for &(attr_name, variant_name) in ROUTE_ATTRS {
            if attr.path().is_ident(attr_name) {
                let path = if matches!(attr.meta, syn::Meta::Path(_)) {
                    "/".to_string()
                } else {
                    attr.parse_args::<LitStr>()?.value()
                };
                return Ok(Some((idx, variant_name, path)));
            }
        }
    }
    Ok(None)
}

fn build_param_extractions(
    inputs: &mut Punctuated<FnArg, Token![,]>,
) -> syn::Result<(Vec<TokenStream>, TokenStream, Vec<syn::Ident>, Option<syn::Type>)> {
    let mut non_consuming = Vec::new();
    let mut consuming: Option<TokenStream> = None;
    let mut call_args = Vec::new();
    let mut body_ty: Option<syn::Type> = None;

    for (arg_idx, fn_arg) in inputs.iter_mut().enumerate() {
        let FnArg::Typed(pat_type) = fn_arg else {
            continue;
        };
        let arg_var = format_ident!("__arg_{arg_idx}");
        let kind = take_param_kind(pat_type)?;
        let ty = &pat_type.ty;
        match kind {
            ParamKind::Param(key) => {
                non_consuming.push(quote! {
                    let #arg_var: #ty = ctx.param_as(#key)?;
                });
            }
            ParamKind::Query => {
                non_consuming.push(quote! {
                    let #arg_var: #ty = ctx.query()?;
                });
            }
            ParamKind::Inject => {
                let inner = extract_arc_inner(ty).ok_or_else(|| {
                    syn::Error::new(
                        ty.span(),
                        "#[inject] route parameter must have type Arc<Service>",
                    )
                })?;
                non_consuming.push(quote! {
                    let #arg_var: #ty = ctx.resolve::<#inner>().await?;
                });
            }
            ParamKind::Ext => {
                non_consuming.push(quote! {
                    let #arg_var: #ty = ctx.extension::<#ty>().cloned().ok_or_else(|| {
                        ::vanta::core::HttpException::internal_server_error("Missing expected request extension")
                    })?;
                });
            }
            ParamKind::Body => {
                if consuming.is_some() {
                    return Err(syn::Error::new(
                        pat_type.span(),
                        "Only one consuming parameter (#[body] or #[ctx]) is allowed per route handler",
                    ));
                }
                body_ty = Some((**ty).clone());
                consuming = Some(quote! {
                    let #arg_var: #ty = ctx.json().await?;
                });
            }
            ParamKind::Ctx => {
                if consuming.is_some() {
                    return Err(syn::Error::new(
                        pat_type.span(),
                        "Only one consuming parameter (#[body] or #[ctx]) is allowed per route handler",
                    ));
                }
                consuming = Some(quote! {
                    let #arg_var: ::vanta::core::RouteContext = ctx;
                });
            }
        }
        call_args.push(arg_var);
    }

    Ok((non_consuming, consuming.unwrap_or_default(), call_args, body_ty))
}

enum ParamKind {
    Body,
    Param(String),
    Query,
    Inject,
    Ext,
    Ctx,
}

fn take_param_kind(pat_type: &mut PatType) -> syn::Result<ParamKind> {
    let mut found_idx = None;
    let mut kind = None;

    for (idx, attr) in pat_type.attrs.iter().enumerate() {
        for name in PARAM_ATTRS {
            if attr.path().is_ident(name) {
                found_idx = Some(idx);
                kind = Some(match *name {
                    "body" => ParamKind::Body,
                    "query" => ParamKind::Query,
                    "inject" => ParamKind::Inject,
                    "ext" => ParamKind::Ext,
                    "ctx" => ParamKind::Ctx,
                    "param" => {
                        let key = if matches!(attr.meta, syn::Meta::Path(_)) {
                            match &*pat_type.pat {
                                Pat::Ident(pi) => pi.ident.to_string(),
                                _ => {
                                    return Err(syn::Error::new_spanned(
                                        attr,
                                        "Provide param name like #[param(\"id\")]",
                                    ));
                                }
                            }
                        } else {
                            attr.parse_args::<LitStr>()?.value()
                        };
                        ParamKind::Param(key)
                    }
                    _ => unreachable!(),
                });
                break;
            }
        }
        if found_idx.is_some() {
            break;
        }
    }

    if let Some(idx) = found_idx {
        pat_type.attrs.remove(idx);
        return Ok(kind.unwrap());
    }

    if is_route_context_type(&pat_type.ty) {
        return Ok(ParamKind::Ctx);
    }

    Err(syn::Error::new(
        pat_type.span(),
        "Route handler parameters must use #[body], #[param], #[query], #[inject], #[ext], or #[ctx]",
    ))
}

fn is_route_context_type(ty: &Type) -> bool {
    if let Type::Path(tp) = ty {
        return tp
            .path
            .segments
            .last()
            .is_some_and(|s| s.ident == "RouteContext");
    }
    false
}

fn take_version_attr(attrs: &mut Vec<Attribute>) -> syn::Result<Option<String>> {
    let mut version = None;
    let mut keep = Vec::with_capacity(attrs.len());
    for attr in attrs.drain(..) {
        if attr.path().is_ident("version") {
            version = Some(attr.parse_args::<LitStr>()?.value());
        } else {
            keep.push(attr);
        }
    }
    *attrs = keep;
    Ok(version)
}

fn take_metadata_attrs(attrs: &mut Vec<Attribute>) -> syn::Result<Vec<(String, TokenStream)>> {
    let mut meta = Vec::new();
    let mut keep = Vec::with_capacity(attrs.len());
    for attr in attrs.drain(..) {
        if attr.path().is_ident("meta") {
            let parsed: MetaArg = attr.parse_args()?;
            meta.push((parsed.key.value(), parsed.value));
        } else if attr.path().is_ident("roles") {
            let parsed = attr.parse_args_with(Punctuated::<LitStr, Token![,]>::parse_terminated)?;
            let roles: Vec<_> = parsed.into_iter().collect();
            meta.push(("roles".to_string(), quote!([#(#roles),*])));
        } else {
            keep.push(attr);
        }
    }
    *attrs = keep;
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn expands_controller_routes_and_metadata() {
        let item: ItemImpl = parse_quote! {
            #[version("1")]
            #[roles("admin")]
            impl UsersController {
                #[get("/:id")]
                #[use_guards(AuthGuard)]
                async fn find_one(&self, #[param] id: u64) -> String {
                    id.to_string()
                }
            }
        };

        let out = expand_controller(quote!("/users"), item)
            .unwrap()
            .to_string();
        assert!(out.contains("impl :: vanta :: core :: Controller for UsersController"));
        assert!(out.contains("RouteMethod :: Get"));
        assert!(out.contains("use_guard (AuthGuard)"));
        assert!(out.contains("param_as (\"id\")"));
    }

    #[test]
    fn rejects_multiple_consuming_parameters() {
        let item: ItemImpl = parse_quote! {
            impl BadController {
                #[post("/")]
                async fn create(&self, #[body] a: String, #[ctx] b: RouteContext) -> String {
                    a
                }
            }
        };
        assert!(expand_controller(quote!("/bad"), item).is_err());
    }
}
