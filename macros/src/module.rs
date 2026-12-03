use crate::enhancers::parse_bracketed_list;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Expr, Ident, ItemStruct, LitBool, Token, Type, braced, parenthesized,
    parse::{Parse, ParseStream},
};

#[derive(Clone, Copy)]
enum AppTokenKind {
    Guard,
    Interceptor,
    Pipe,
    Filter,
}

impl AppTokenKind {
    fn from_ident(ident: &Ident) -> syn::Result<Self> {
        match ident.to_string().as_str() {
            "APP_GUARD" => Ok(Self::Guard),
            "APP_INTERCEPTOR" => Ok(Self::Interceptor),
            "APP_PIPE" => Ok(Self::Pipe),
            "APP_FILTER" => Ok(Self::Filter),
            other => Err(syn::Error::new_spanned(
                ident,
                format!(
                    "Unknown provider token '{other}'; expected APP_GUARD, APP_INTERCEPTOR, APP_PIPE, or APP_FILTER"
                ),
            )),
        }
    }

    fn slot_name(self) -> &'static str {
        match self {
            Self::Guard => "guard",
            Self::Interceptor => "interceptor",
            Self::Pipe => "pipe",
            Self::Filter => "filter",
        }
    }
}

enum ProviderEntry {
    Type(Type),
    UseClass { token: AppTokenKind, class: Type },
    UseValue { token: AppTokenKind, value: Expr },
}

impl Parse for ProviderEntry {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(syn::token::Brace) {
            let content;
            braced!(content in input);
            let mut token: Option<AppTokenKind> = None;
            let mut class: Option<Type> = None;
            let mut value: Option<Expr> = None;

            while !content.is_empty() {
                let key: Ident = content.parse()?;
                if content.peek(Token![:]) {
                    content.parse::<Token![:]>()?;
                } else {
                    content.parse::<Token![=]>()?;
                }

                match key.to_string().as_str() {
                    "provide" => {
                        let tok_path: syn::Path = content.parse()?;
                        let tok_ident = tok_path
                            .segments
                            .last()
                            .map(|s| &s.ident)
                            .ok_or_else(|| syn::Error::new_spanned(&tok_path, "expected token"))?;
                        token = Some(AppTokenKind::from_ident(tok_ident)?);
                    }
                    "useClass" | "use_class" => {
                        class = Some(content.parse()?);
                    }
                    "useValue" | "use_value" => {
                        value = Some(content.parse()?);
                    }
                    other => {
                        return Err(syn::Error::new_spanned(
                            key,
                            format!("Unknown provider binding key '{other}'; expected provide, useClass, or useValue"),
                        ));
                    }
                }

                if content.peek(Token![,]) {
                    content.parse::<Token![,]>()?;
                }
            }

            let tok = token.ok_or_else(|| input.error("missing `provide: APP_*` in provider entry"))?;
            return match (class, value) {
                (Some(c), None) => Ok(Self::UseClass { token: tok, class: c }),
                (None, Some(v)) => Ok(Self::UseValue { token: tok, value: v }),
                _ => Err(input.error("provider binding must specify exactly one of `useClass` or `useValue`")),
            };
        }

        if input.peek(Ident) {
            let fork = input.fork();
            let kw: Ident = fork.parse()?;
            if kw == "provide" && fork.peek(syn::token::Paren) {
                let _: Ident = input.parse()?;
                let inner;
                parenthesized!(inner in input);
                let tok_path: syn::Path = inner.parse()?;
                let tok_ident = tok_path
                    .segments
                    .last()
                    .map(|s| &s.ident)
                    .ok_or_else(|| syn::Error::new_spanned(&tok_path, "expected token"))?;
                let tok = AppTokenKind::from_ident(tok_ident)?;
                inner.parse::<Token![,]>()?;
                let class: Type = inner.parse()?;
                return Ok(Self::UseClass { token: tok, class });
            }
        }

        Ok(Self::Type(input.parse()?))
    }
}

impl ProviderEntry {
    fn to_builder_calls(&self) -> TokenStream {
        match self {
            Self::Type(ty) => quote!(.provider::<#ty>()),
            Self::UseClass { token, class } => {
                let method = format_ident!("use_global_{}_provider", token.slot_name());
                quote!(.provider::<#class>().#method::<#class>())
            }
            Self::UseValue { token, value } => {
                let method = format_ident!("use_global_{}", token.slot_name());
                quote!(.#method(#value))
            }
        }
    }
}

#[derive(Default)]
struct ModuleArgs {
    imports: Vec<Type>,
    providers: Vec<ProviderEntry>,
    controllers: Vec<Type>,
    exports: Vec<Type>,
    export_modules: Vec<Type>,
    global: bool,
    configure: bool,
}

impl Parse for ModuleArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let key_str = key.to_string();
            match key_str.as_str() {
                "global" => args.global = parse_optional_bool(input)?,
                "configure" => args.configure = parse_optional_bool(input)?,
                "imports" => args.imports = parse_bracketed_list(input)?,
                "providers" => args.providers = parse_bracketed_list(input)?,
                "controllers" => args.controllers = parse_bracketed_list(input)?,
                "exports" => args.exports = parse_bracketed_list(input)?,
                "export_modules" => args.export_modules = parse_bracketed_list(input)?,
                other => {
                    return Err(syn::Error::new_spanned(
                        key,
                        format!("Unknown #[module(...)] key '{other}'"),
                    ));
                }
            }

            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(args)
    }
}

fn parse_optional_bool(input: ParseStream<'_>) -> syn::Result<bool> {
    if input.peek(Token![=]) {
        input.parse::<Token![=]>()?;
        Ok(input.parse::<LitBool>()?.value)
    } else {
        Ok(true)
    }
}

pub fn expand_module(attr_args: TokenStream, item: ItemStruct) -> syn::Result<TokenStream> {
    let args = syn::parse2::<ModuleArgs>(attr_args)?;
    let ident = &item.ident;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();

    let global_call = args.global.then(|| quote!(.global()));
    let imports_calls = args.imports.iter().map(|t| quote!(.import::<#t>()));
    let providers_calls = args.providers.iter().map(ProviderEntry::to_builder_calls);
    let controllers_calls = args.controllers.iter().map(|t| quote!(.controller::<#t>()));
    let exports_calls = args.exports.iter().map(|t| quote!(.export::<#t>()));
    let export_mod_calls = args
        .export_modules
        .iter()
        .map(|t| quote!(.export_module::<#t>()));
    let configure_call = args
        .configure
        .then(|| quote!(.configure_middleware(Self::configure)));

    Ok(quote! {
        #item

        impl #impl_generics ::vanta::core::VantaModule for #ident #ty_generics #where_clause {
            fn register() -> ::vanta::core::ModuleDefinition {
                ::vanta::core::ModuleBuilder::for_module::<Self>()
                    #global_call
                    #(#imports_calls)*
                    #(#providers_calls)*
                    #(#controllers_calls)*
                    #(#exports_calls)*
                    #(#export_mod_calls)*
                    #configure_call
                    .build()
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn module_expands_providers_controllers_and_app_enhancer_tokens() {
        let input: ItemStruct = parse_quote! {
            struct SampleModule;
        };
        let out = expand_module(
            quote!(
                providers = [
                    SvcA,
                    { provide: APP_GUARD, useClass: GuardA },
                    { provide: APP_INTERCEPTOR, useClass: LoggingInterceptor },
                ],
                controllers = [CtrlA],
                global = true
            ),
            input,
        )
        .unwrap()
        .to_string();
        assert!(out.contains("impl :: vanta :: core :: VantaModule for SampleModule"));
        assert!(out.contains(". global ()"));
        assert!(out.contains(". provider :: < SvcA > ()"));
        assert!(out.contains(". controller :: < CtrlA > ()"));
        assert!(out.contains(". provider :: < GuardA > () . use_global_guard_provider :: < GuardA > ()"));
        assert!(out.contains(
            ". provider :: < LoggingInterceptor > () . use_global_interceptor_provider :: < LoggingInterceptor > ()"
        ));
    }

    #[test]
    fn module_rejects_removed_global_enhancer_keys() {
        let input: ItemStruct = parse_quote! {
            struct BadModule;
        };
        let err = expand_module(quote!(global_interceptor_providers = [Foo]), input).unwrap_err();
        assert!(err.to_string().contains("Unknown #[module(...)] key"));
    }
}
