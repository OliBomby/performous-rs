//! Keep one definition of game data while the native tests still share
//! these structures. The game needs no exported C++ operations, vector
//! constructors or exception handlers.
#![forbid(unsafe_code)]
use proc_macro::TokenStream;
use quote::quote;
use syn::{Attribute, Item, ItemMod, parse_macro_input, parse_quote};

fn data_attribute(a: &Attribute) -> bool {
    ["derive", "cfg", "doc", "allow"]
        .iter()
        .any(|name| a.path().is_ident(name))
}

/// Emit ordinary Rust records and integer-backed constants. Preserve the
/// layout of vertex/uniform data and allow unknown values in file formats.
#[proc_macro_attribute]
pub fn data(imports: TokenStream, input: TokenStream) -> TokenStream {
    let ItemMod {
        ident,
        vis,
        content,
        ..
    } = parse_macro_input!(input as ItemMod);
    let mut items = Vec::new();
    if !imports.is_empty() {
        let imports = parse_macro_input!(imports as syn::UseTree);
        items.push(quote!(pub use #imports;));
    }
    for item in content.expect("inline data declarations").1 {
        match item {
            Item::Struct(mut s) => {
                s.attrs.retain(data_attribute);
                s.vis = parse_quote!(pub);
                for field in &mut s.fields {
                    field.vis = parse_quote!(pub);
                    field.attrs.retain(data_attribute);
                }
                items.push(quote!(#[repr(C)] #s));
            }
            Item::Enum(e) => {
                let name = &e.ident;
                let repr: syn::Ident = e
                    .attrs
                    .iter()
                    .find(|a| a.path().is_ident("repr"))
                    .map(|a| a.parse_args().expect("integer representation"))
                    .unwrap_or_else(|| parse_quote!(u8));
                let mut next = quote!(0);
                let mut constants = Vec::new();
                let mut names = Vec::new();
                for variant in e.variants {
                    let v = variant.ident;
                    let value = match variant.discriminant {
                        Some((_, n)) => quote!(#n),
                        None => next,
                    };
                    constants.push(quote!(pub const #v: Self = Self { repr: #value };));
                    names.push(v.clone());
                    next = quote!(Self::#v.repr + 1);
                }
                items.push(quote! {
                    #[derive(Clone, Copy, PartialEq, Eq)]
                    #[repr(transparent)]
                    pub struct #name { pub repr: #repr }
                    #[allow(non_upper_case_globals)]
                    impl #name { #(#constants)* }
                    impl std::fmt::Debug for #name {
                        fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                            match *self {
                                #(Self::#names => out.write_str(stringify!(#names)),)*
                                _ => write!(out, "{}({})", stringify!(#name), self.repr),
                            }
                        }
                    }
                });
            }
            Item::ForeignMod(_) | Item::Impl(_) => {}
            _ => {
                return syn::Error::new_spanned(item, "expected a record, enum or test binding")
                    .into_compile_error()
                    .into();
            }
        }
    }
    quote!(#vis mod #ident { #(#items)* }).into()
}
