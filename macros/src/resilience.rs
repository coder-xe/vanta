use proc_macro2::TokenStream;
use quote::quote;
use syn::ItemFn;

pub fn expand_resilient(item: ItemFn) -> syn::Result<TokenStream> {
    Ok(quote! {
        #item
    })
}
