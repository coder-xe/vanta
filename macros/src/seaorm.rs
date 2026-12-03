use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Expr, Lit};

pub fn expand_derive_entity(input: DeriveInput) -> syn::Result<TokenStream> {
    let struct_name = &input.ident;
    let mut table_name = struct_name.to_string().to_ascii_lowercase();
    let mut primary_key = "id".to_string();

    for attr in &input.attrs {
        if !attr.path().is_ident("seaorm") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("table_name") {
                let expr: Expr = meta.value()?.parse()?;
                if let Expr::Lit(expr_lit) = expr
                    && let Lit::Str(s) = expr_lit.lit
                {
                    table_name = s.value();
                }
                Ok(())
            } else if meta.path.is_ident("primary_key") {
                let expr: Expr = meta.value()?.parse()?;
                if let Expr::Lit(expr_lit) = expr
                    && let Lit::Str(s) = expr_lit.lit
                {
                    primary_key = s.value();
                }
                Ok(())
            } else {
                Err(meta.error("unsupported #[seaorm(...)] attribute"))
            }
        })?;
    }

    Ok(quote! {
        impl ::vanta::seaorm::Entity for #struct_name {
            fn table_name() -> &'static str {
                #table_name
            }

            fn primary_key() -> &'static str {
                #primary_key
            }
        }
    })
}
