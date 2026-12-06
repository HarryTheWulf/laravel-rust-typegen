mod attrs;
mod case;
mod operation;
mod schema;

use proc_macro::TokenStream;
use syn::{DeriveInput, ItemFn, parse_macro_input};

/// Derives `openapi::Schema`, the JSON Schema a type has in the OpenAPI document.
///
/// Reads the same `#[serde(..)]` attributes serde does, the `#[validate(..)]` rules of
/// `#[laravel::input]` and `#[laravel::query]` structs, and doc comments. `#[schema(..)]` adjusts
/// the rest: `rename`, `description`, `example`, and `deprecated` on the type, and `with = Type`,
/// `format`, `description`, `example`, `nullable`, `deprecated`, and `skip` on a field.
#[proc_macro_derive(Schema, attributes(schema, serde, validate))]
pub fn derive_schema(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    schema::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Documents a handler as an OpenAPI operation.
///
/// The handler's extractors become its parameters and request body, its return type its
/// responses, and its doc comment the summary and description. Arguments: `summary`,
/// `description`, `operation_id`, `tag`, `tags(..)`, `deprecated`, `skip`, `body = Type`,
/// `response = Type`, and `responses(404, 409 = "Already booked")`.
#[proc_macro_attribute]
pub fn operation(args: TokenStream, input: TokenStream) -> TokenStream {
    let function = parse_macro_input!(input as ItemFn);

    operation::parse_options(args.into())
        .and_then(|options| operation::expand(options, function))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
