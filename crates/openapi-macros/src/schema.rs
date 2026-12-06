use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Fields, GenericParam, Type, parse_quote};

use crate::attrs::{self, Container, Renames};
use crate::case::Case;

pub fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let container = attrs::container(&input.attrs)?;
    let ident = &input.ident;

    let mut generics = input.generics.clone();
    for param in &mut generics.params {
        if let GenericParam::Type(param) = param {
            param.bounds.push(parse_quote!(::openapi::Schema));
        }
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    let base = container.schema_name.clone().unwrap_or_else(|| {
        container
            .rename
            .serialize
            .clone()
            .unwrap_or_else(|| ident.unraw().to_string())
    });
    let type_params: Vec<_> = input
        .generics
        .params
        .iter()
        .filter_map(|param| match param {
            GenericParam::Type(param) => Some(&param.ident),
            _ => None,
        })
        .collect();
    let name = if type_params.is_empty() {
        quote!(::std::option::Option::Some(::std::string::String::from(#base)))
    } else {
        quote! {
            ::std::option::Option::Some(
                ::std::string::String::from(#base)
                    #(+ &<#type_params as ::openapi::Schema>::name().unwrap_or_else(|| ::std::string::String::from("Value")))*
            )
        }
    };

    let body = match &input.data {
        Data::Struct(data) => structure(&container, &data.fields)?,
        Data::Enum(data) => enumeration(&container, data)?,
        Data::Union(_) => return Err(syn::Error::new_spanned(ident, "unions have no schema")),
    };

    let converted = conversions(&container);
    let meta = container_meta(&container);
    let access = container.access.as_ref().map(|access| {
        quote! {
            fn __access() -> ::std::option::Option<::openapi::__private::Access> {
                ::std::option::Option::Some(#access)
            }
        }
    });

    Ok(quote! {
        impl #impl_generics ::openapi::Schema for #ident #ty_generics #where_clause {
            fn name() -> ::std::option::Option<::std::string::String> {
                #name
            }

            fn schema(generator: &mut ::openapi::Generator) -> ::openapi::__private::Value {
                #converted
                let schema = { #body };
                ::openapi::__private::annotate(schema, &#meta)
            }

            #access
        }
    })
}

fn conversions(container: &Container) -> TokenStream {
    let into = container.into.as_ref().map(|ty| {
        quote! {
            if generator.mode() == ::openapi::Mode::Output {
                return generator.subschema::<#ty>();
            }
        }
    });
    let from = container.from.as_ref().map(|ty| {
        quote! {
            if generator.mode() == ::openapi::Mode::Input {
                return generator.subschema::<#ty>();
            }
        }
    });
    quote!(#into #from)
}

fn container_meta(container: &Container) -> TokenStream {
    let description = option_str(container.description.as_deref());
    let deprecated = container.deprecated;
    let example = match &container.example {
        Some(example) => quote!(::std::option::Option::Some(#example)),
        None => quote!(::std::option::Option::None),
    };
    quote! {
        ::openapi::__private::Annotations {
            description: #description,
            deprecated: #deprecated,
            example: #example,
            format: ::std::option::Option::None,
            nullable: false,
        }
    }
}

fn option_str(value: Option<&str>) -> TokenStream {
    match value {
        Some(value) => quote!(::std::option::Option::Some(#value)),
        None => quote!(::std::option::Option::None),
    }
}

fn keys(renames: &Renames, rename_all: &attrs::RenameAll, name: &str, variant: bool) -> (String, String) {
    let apply = |case: Option<Case>| match case {
        Some(case) if variant => case.variant(name),
        Some(case) => case.field(name),
        None => name.to_owned(),
    };
    (
        renames.serialize.clone().unwrap_or_else(|| apply(rename_all.serialize)),
        renames
            .deserialize
            .clone()
            .unwrap_or_else(|| apply(rename_all.deserialize)),
    )
}

fn structure(container: &Container, fields: &Fields) -> syn::Result<TokenStream> {
    match fields {
        Fields::Named(named) => {
            let fields = named_fields(container.default, &container.rename_all, &named.named)?;
            let deny = container.deny_unknown_fields;
            Ok(quote! {
                let mut object = ::openapi::__private::Object::new();
                #fields
                object.finish(generator, #deny)
            })
        }
        Fields::Unnamed(unnamed) if unnamed.unnamed.len() == 1 || container.transparent => {
            let field = unnamed.unnamed.first().expect("one field");
            let field_attrs = attrs::field(&field.attrs)?;
            let ty = field_attrs.with.as_ref().unwrap_or(&field.ty);
            Ok(quote!(generator.subschema::<#ty>()))
        }
        Fields::Unnamed(unnamed) => {
            let items = unnamed.unnamed.iter().map(|field| {
                let ty = &field.ty;
                quote!(generator.subschema::<#ty>())
            });
            Ok(quote!(::openapi::__private::tuple(::std::vec![#(#items),*])))
        }
        Fields::Unit => Ok(quote!(::openapi::__private::null())),
    }
}

fn named_fields(
    container_default: bool,
    rename_all: &attrs::RenameAll,
    fields: &syn::punctuated::Punctuated<syn::Field, syn::Token![,]>,
) -> syn::Result<TokenStream> {
    let mut tokens = Vec::new();

    for field in fields {
        let options = attrs::field(&field.attrs)?;
        if options.skip_serializing && options.skip_deserializing {
            continue;
        }

        let name = field.ident.as_ref().expect("named field").unraw().to_string();
        let (serialize_key, deserialize_key) = keys(&options.rename, rename_all, &name, false);
        let ty = &field.ty;
        let skip_serializing = options.skip_serializing;
        let skip_deserializing = options.skip_deserializing;

        if options.flatten {
            tokens.push(quote! {
                if generator.mode().includes(#skip_serializing, #skip_deserializing) {
                    let key = generator.mode().pick(#serialize_key, #deserialize_key);
                    <#ty as ::openapi::Schema>::__flatten(generator, &mut object, key);
                }
            });
            continue;
        }

        let schema_ty: &Type = options.with.as_ref().unwrap_or(ty);
        let has_with = options.with.is_some();
        let serialize_with = options.serialize_with && !has_with;
        let deserialize_with = options.deserialize_with && !has_with;
        let description = option_str(options.description.as_deref());
        let format = option_str(options.format.as_deref());
        let deprecated = options.deprecated;
        let nullable = options.nullable;
        let default = options.default || container_default;
        let skip_if = options.skip_serializing_if;
        let rules = &options.rules;
        let example = match &options.example {
            Some(example) => quote!(::std::option::Option::Some(#example)),
            None => quote!(::std::option::Option::None),
        };

        tokens.push(quote! {
            if generator.mode().includes(#skip_serializing, #skip_deserializing) {
                let mode = generator.mode();
                let opaque = match mode {
                    ::openapi::Mode::Output => #serialize_with,
                    ::openapi::Mode::Input => #deserialize_with,
                };
                let schema = if opaque {
                    ::openapi::__private::any()
                } else {
                    generator.subschema::<#schema_ty>()
                };
                object.field(generator, ::openapi::__private::FieldSpec {
                    key: mode.pick(#serialize_key, #deserialize_key),
                    schema,
                    optional: <#schema_ty as ::openapi::Schema>::__optional(mode),
                    default: #default,
                    skip_if: #skip_if,
                    rules: &[#(#rules),*],
                    annotations: ::openapi::__private::Annotations {
                        description: #description,
                        deprecated: #deprecated,
                        example: #example,
                        format: #format,
                        nullable: #nullable,
                    },
                });
            }
        });
    }

    Ok(quote!(#(#tokens)*))
}

fn enumeration(container: &Container, data: &syn::DataEnum) -> syn::Result<TokenStream> {
    let unit_only = data
        .variants
        .iter()
        .all(|variant| matches!(variant.fields, Fields::Unit));

    if unit_only && container.tag.is_none() && !container.untagged {
        let mut entries = Vec::new();
        for variant in &data.variants {
            let options = attrs::variant(&variant.attrs)?;
            if options.other {
                continue;
            }
            let (serialize, deserialize) = keys(
                &options.rename,
                &container.rename_all,
                &variant.ident.unraw().to_string(),
                true,
            );
            let skip_serializing = options.skip_serializing;
            let skip_deserializing = options.skip_deserializing;
            entries.push(quote! {
                if generator.mode().includes(#skip_serializing, #skip_deserializing) {
                    values.push(generator.mode().pick(#serialize, #deserialize));
                }
            });
        }
        return Ok(quote! {
            let mut values: ::std::vec::Vec<&'static str> = ::std::vec::Vec::new();
            #(#entries)*
            ::openapi::__private::string_enum(&values)
        });
    }

    let mut variants = Vec::new();
    for variant in &data.variants {
        let options = attrs::variant(&variant.attrs)?;
        if options.other {
            continue;
        }
        let (serialize, deserialize) = keys(
            &options.rename,
            &container.rename_all,
            &variant.ident.unraw().to_string(),
            true,
        );
        let skip_serializing = options.skip_serializing;
        let skip_deserializing = options.skip_deserializing;
        let description = option_str(options.description.as_deref());
        let deprecated = options.deprecated;

        let payload = match &variant.fields {
            Fields::Unit => quote!(::std::option::Option::None),
            Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
                let ty = &fields.unnamed.first().expect("one field").ty;
                if container.tag.is_some() && container.content.is_none() && !container.untagged && !options.untagged {
                    quote!(::std::option::Option::Some(generator.inline::<#ty>()))
                } else {
                    quote!(::std::option::Option::Some(generator.subschema::<#ty>()))
                }
            }
            Fields::Unnamed(fields) => {
                let items = fields.unnamed.iter().map(|field| {
                    let ty = &field.ty;
                    quote!(generator.subschema::<#ty>())
                });
                quote!(::std::option::Option::Some(::openapi::__private::tuple(
                    ::std::vec![#(#items),*]
                )))
            }
            Fields::Named(fields) => {
                let rename_all = if options.rename_all.serialize.is_some() || options.rename_all.deserialize.is_some() {
                    &options.rename_all
                } else {
                    &attrs::RenameAll::default()
                };
                let fields = named_fields(false, rename_all, &fields.named)?;
                quote!(::std::option::Option::Some({
                    let mut object = ::openapi::__private::Object::new();
                    #fields
                    object.finish(generator, false)
                }))
            }
        };

        let shape = if container.untagged || options.untagged {
            quote!(::openapi::__private::Tagging::Untagged)
        } else if let Some(tag) = &container.tag {
            match &container.content {
                Some(content) => quote!(::openapi::__private::Tagging::Adjacent(#tag, #content)),
                None => quote!(::openapi::__private::Tagging::Internal(#tag)),
            }
        } else {
            quote!(::openapi::__private::Tagging::External)
        };

        variants.push(quote! {
            if generator.mode().includes(#skip_serializing, #skip_deserializing) {
                let payload: ::std::option::Option<::openapi::__private::Value> = #payload;
                let variant = ::openapi::__private::variant(
                    #shape,
                    generator.mode().pick(#serialize, #deserialize),
                    payload,
                );
                variants.push(::openapi::__private::annotate(variant, &::openapi::__private::Annotations {
                    description: #description,
                    deprecated: #deprecated,
                    example: ::std::option::Option::None,
                    format: ::std::option::Option::None,
                    nullable: false,
                }));
            }
        });
    }

    Ok(quote! {
        let mut variants: ::std::vec::Vec<::openapi::__private::Value> = ::std::vec::Vec::new();
        #(#variants)*
        ::openapi::__private::one_of(variants)
    })
}
