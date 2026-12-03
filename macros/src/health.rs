use proc_macro2::TokenStream;
use quote::quote;
use syn::DeriveInput;

pub fn expand_derive_health_indicator(input: DeriveInput) -> syn::Result<TokenStream> {
    let struct_name = &input.ident;
    let indicator_name = struct_name.to_string().to_ascii_lowercase();

    Ok(quote! {
        impl ::vanta::health::HealthIndicator for #struct_name {
            fn name(&self) -> &'static str {
                #indicator_name
            }

            fn check(&self) -> ::vanta::core::BoxFuture<'_, ::vanta::health::HealthCheckResult> {
                Box::pin(async move { ::vanta::health::HealthCheckResult::up() })
            }
        }
    })
}
