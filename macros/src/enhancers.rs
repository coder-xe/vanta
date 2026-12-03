use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Attribute, Expr, Token, Type, bracketed,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

/// Parses `= [item1, item2, ...]` from a `#[module(...)]` key-value pair.
pub(crate) fn parse_bracketed_list<T: Parse>(input: ParseStream<'_>) -> syn::Result<Vec<T>> {
    input.parse::<Token![=]>()?;
    let content;
    bracketed!(content in input);
    let items = Punctuated::<T, Token![,]>::parse_terminated(&content)?;
    Ok(items.into_iter().collect())
}

#[derive(Default)]
pub(crate) struct EnhancerPair {
    pub instances: Vec<Expr>,
    pub providers: Vec<Type>,
}

impl EnhancerPair {
    fn is_empty(&self) -> bool {
        self.instances.is_empty() && self.providers.is_empty()
    }
}

/// Shared representation of guards, interceptors, pipes, and exception filters
/// across `#[controller]`, route handlers, and `#[module]`.
#[derive(Default)]
pub(crate) struct EnhancerSet {
    pub guards: EnhancerPair,
    pub interceptors: EnhancerPair,
    pub pipes: EnhancerPair,
    pub filters: EnhancerPair,
}

impl EnhancerSet {
    /// Extracts enhancer attributes (`#[use_guards(...)]`, `#[use_guard_providers(...)]`, etc.)
    /// from `attrs`, leaving unrelated attributes intact.
    pub fn take_from_attrs(attrs: &mut Vec<Attribute>) -> syn::Result<Self> {
        let mut set = Self::default();
        let mut keep = Vec::with_capacity(attrs.len());
        for attr in attrs.drain(..) {
            let ident = attr.path().get_ident().map(ToString::to_string);
            match ident.as_deref() {
                Some("use_guards") => set.guards.instances.extend(parse_attr_list(&attr)?),
                Some("use_guard_providers") => set.guards.providers.extend(parse_attr_list(&attr)?),
                Some("use_interceptors") => {
                    set.interceptors.instances.extend(parse_attr_list(&attr)?)
                }
                Some("use_interceptor_providers") => {
                    set.interceptors.providers.extend(parse_attr_list(&attr)?)
                }
                Some("use_pipes") => set.pipes.instances.extend(parse_attr_list(&attr)?),
                Some("use_pipe_providers") => set.pipes.providers.extend(parse_attr_list(&attr)?),
                Some("use_filters") => set.filters.instances.extend(parse_attr_list(&attr)?),
                Some("use_filter_providers") => {
                    set.filters.providers.extend(parse_attr_list(&attr)?)
                }
                _ => keep.push(attr),
            }
        }
        *attrs = keep;
        Ok(set)
    }

    /// Generates `guard_entries`, `interceptor_entries`, `pipe_entries`, and `filter_entries`
    /// methods for `impl ::vanta::core::Controller`.
    pub fn to_controller_trait_fns(&self) -> TokenStream {
        self.to_entry_fns("", false, false)
    }

    /// Generates `pub fn __vanta_*_entries` inherent helpers on a `#[controller]` struct.
    pub fn to_struct_helper_fns(&self) -> TokenStream {
        self.to_entry_fns("__vanta_", true, true)
    }

    fn to_entry_fns(&self, name_prefix: &str, is_pub: bool, always_emit: bool) -> TokenStream {
        let vis = if is_pub { quote!(pub) } else { TokenStream::new() };
        let slots = [
            (
                "guard_entries",
                quote!(::vanta::core::CanActivate),
                &self.guards,
            ),
            (
                "interceptor_entries",
                quote!(::vanta::core::VantaInterceptor),
                &self.interceptors,
            ),
            (
                "pipe_entries",
                quote!(::vanta::core::PipeTransform),
                &self.pipes,
            ),
            (
                "filter_entries",
                quote!(::vanta::core::ExceptionFilter),
                &self.filters,
            ),
        ];

        let fns = slots.into_iter().map(|(fn_name, trait_path, pair)| {
            if !always_emit && pair.is_empty() {
                return TokenStream::new();
            }
            let fn_ident = format_ident!("{name_prefix}{fn_name}");
            let inst_items = pair
                .instances
                .iter()
                .map(|e| quote!(::vanta::core::EnhancerEntry::Instance(::std::sync::Arc::new(#e))));
            let prov_items = pair
                .providers
                .iter()
                .map(|t| quote!(::vanta::core::EnhancerEntry::from_provider::<#t>(|inst| inst)));
            quote! {
                #vis fn #fn_ident() -> ::std::vec::Vec<::vanta::core::EnhancerEntry<dyn #trait_path>> {
                    ::std::vec![#(#inst_items,)* #(#prov_items,)*]
                }
            }
        });

        quote!(#(#fns)*)
    }

    /// Generates chained `.use_guard(...)`, `.use_guard_provider::<...>()`, etc. calls on `RouteDefinition`.
    pub fn to_route_builder_calls(&self) -> TokenStream {
        self.to_builder_calls(
            ("use_guard", "use_guard_provider"),
            ("use_interceptor", "use_interceptor_provider"),
            ("use_pipe", "use_pipe_provider"),
            ("use_filter", "use_filter_provider"),
        )
    }

    fn to_builder_calls(
        &self,
        guard_methods: (&str, &str),
        interceptor_methods: (&str, &str),
        pipe_methods: (&str, &str),
        filter_methods: (&str, &str),
    ) -> TokenStream {
        let pairs = [
            (&self.guards, guard_methods),
            (&self.interceptors, interceptor_methods),
            (&self.pipes, pipe_methods),
            (&self.filters, filter_methods),
        ];

        let calls = pairs.into_iter().flat_map(|(pair, (inst_m, prov_m))| {
            let inst_ident = format_ident!("{inst_m}");
            let prov_ident = format_ident!("{prov_m}");
            let inst_calls = pair
                .instances
                .iter()
                .map(move |e| quote!(.#inst_ident(#e)))
                .collect::<Vec<_>>();
            let prov_calls = pair
                .providers
                .iter()
                .map(move |t| quote!(.#prov_ident::<#t>()))
                .collect::<Vec<_>>();
            inst_calls.into_iter().chain(prov_calls)
        });

        quote!(#(#calls)*)
    }
}

fn parse_attr_list<T: Parse>(attr: &Attribute) -> syn::Result<Vec<T>> {
    let parsed = attr.parse_args_with(Punctuated::<T, Token![,]>::parse_terminated)?;
    Ok(parsed.into_iter().collect())
}
