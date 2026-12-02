use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{DeriveInput, LitStr, parse_macro_input};

/// Marks a struct as the props of an Inertia page component.
///
/// The component defaults to the struct name without a `Props` or `Page` suffix, so
/// `WelcomeProps` renders `Welcome`. Name it explicitly with `#[page("users/Index")]`.
#[proc_macro_derive(Page, attributes(page))]
pub fn derive_page(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    expand_page(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Marks a struct as the props every page shares, as returned by `inertia::Middleware::share`.
#[proc_macro_derive(SharedProps)]
pub fn derive_shared_props(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    expand_entry(&input, quote!(Shared), quote!(impl ::typegen::SharedProps for))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Exports a type to the frontend without tying it to a page, such as a form's request body.
#[proc_macro_derive(Export)]
pub fn derive_export(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    expand_entry(&input, quote!(Export), quote!(impl ::typegen::Export for))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_page(input: &DeriveInput) -> syn::Result<TokenStream2> {
    reject_generics(input)?;

    let ident = &input.ident;
    let component = component_name(input)?;

    Ok(quote! {
        impl ::typegen::Page for #ident {
            const COMPONENT: &'static str = #component;
        }

        ::typegen::__private::inventory::submit! {
            ::typegen::__private::Entry {
                kind: ::typegen::__private::EntryKind::Page(#component),
                schema: ::typegen::__private::schema_of::<#ident>,
            }
        }
    })
}

fn expand_entry(input: &DeriveInput, kind: TokenStream2, marker: TokenStream2) -> syn::Result<TokenStream2> {
    reject_generics(input)?;

    let ident = &input.ident;

    Ok(quote! {
        #marker #ident {}

        ::typegen::__private::inventory::submit! {
            ::typegen::__private::Entry {
                kind: ::typegen::__private::EntryKind::#kind,
                schema: ::typegen::__private::schema_of::<#ident>,
            }
        }
    })
}

fn component_name(input: &DeriveInput) -> syn::Result<String> {
    for attr in &input.attrs {
        if attr.path().is_ident("page") {
            return Ok(attr.parse_args::<LitStr>()?.value());
        }
    }

    let name = input.ident.to_string();
    let component = name
        .strip_suffix("Props")
        .or_else(|| name.strip_suffix("Page"))
        .filter(|stripped| !stripped.is_empty())
        .unwrap_or(&name);

    Ok(component.to_owned())
}

// Inventory needs one concrete schema per entry, so a generic type has nothing to register.
fn reject_generics(input: &DeriveInput) -> syn::Result<()> {
    if input.generics.params.is_empty() {
        Ok(())
    } else {
        Err(syn::Error::new_spanned(
            &input.generics,
            "typegen can't export generic types",
        ))
    }
}
