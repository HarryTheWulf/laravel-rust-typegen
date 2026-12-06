use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, ExprLit, Lit, LitStr, Token, Type, UnOp};

use crate::case::Case;

#[derive(Default)]
pub struct Renames {
    pub serialize: Option<String>,
    pub deserialize: Option<String>,
}

#[derive(Default)]
pub struct RenameAll {
    pub serialize: Option<Case>,
    pub deserialize: Option<Case>,
}

#[derive(Default)]
pub struct Container {
    pub rename: Renames,
    pub rename_all: RenameAll,
    pub tag: Option<String>,
    pub content: Option<String>,
    pub untagged: bool,
    pub transparent: bool,
    pub default: bool,
    pub deny_unknown_fields: bool,
    pub into: Option<Type>,
    pub from: Option<Type>,
    pub schema_name: Option<String>,
    pub description: Option<String>,
    pub example: Option<TokenStream>,
    pub deprecated: bool,
    pub access: Option<TokenStream>,
}

#[derive(Default)]
pub struct Field {
    pub rename: Renames,
    pub skip_serializing: bool,
    pub skip_deserializing: bool,
    pub skip_serializing_if: bool,
    pub default: bool,
    pub flatten: bool,
    pub serialize_with: bool,
    pub deserialize_with: bool,
    pub with: Option<Type>,
    pub description: Option<String>,
    pub example: Option<TokenStream>,
    pub format: Option<String>,
    pub deprecated: bool,
    pub nullable: bool,
    pub rules: Vec<TokenStream>,
}

#[derive(Default)]
pub struct Variant {
    pub rename: Renames,
    pub rename_all: RenameAll,
    pub skip_serializing: bool,
    pub skip_deserializing: bool,
    pub untagged: bool,
    pub other: bool,
    pub description: Option<String>,
    pub deprecated: bool,
}

pub fn docs(attrs: &[Attribute]) -> Option<String> {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|attr| attr.path().is_ident("doc"))
        .filter_map(|attr| match &attr.meta {
            syn::Meta::NameValue(meta) => match &meta.value {
                Expr::Lit(ExprLit {
                    lit: Lit::Str(text), ..
                }) => Some(text.value()),
                _ => None,
            },
            _ => None,
        })
        .map(|line| line.strip_prefix(' ').unwrap_or(&line).trim_end().to_owned())
        .collect();

    let text = lines.join("\n").trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn deprecated(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("deprecated"))
}

pub fn container(attrs: &[Attribute]) -> syn::Result<Container> {
    let mut container = Container {
        description: docs(attrs),
        deprecated: deprecated(attrs),
        ..Container::default()
    };

    for attr in attrs {
        if attr.path().is_ident("serde") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("rename") {
                    container.rename = renames(&meta)?;
                } else if meta.path.is_ident("rename_all") {
                    container.rename_all = rename_all(&meta)?;
                } else if meta.path.is_ident("tag") {
                    container.tag = Some(string(&meta)?);
                } else if meta.path.is_ident("content") {
                    container.content = Some(string(&meta)?);
                } else if meta.path.is_ident("untagged") {
                    container.untagged = true;
                } else if meta.path.is_ident("transparent") {
                    container.transparent = true;
                } else if meta.path.is_ident("default") {
                    container.default = true;
                    skip(&meta)?;
                } else if meta.path.is_ident("deny_unknown_fields") {
                    container.deny_unknown_fields = true;
                } else if meta.path.is_ident("into") {
                    container.into = Some(string(&meta)?.parse_type()?);
                } else if meta.path.is_ident("from") || meta.path.is_ident("try_from") {
                    container.from = Some(string(&meta)?.parse_type()?);
                } else {
                    skip(&meta)?;
                }
                Ok(())
            })?;
        } else if attr.path().is_ident("schema") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("rename") {
                    container.schema_name = Some(string(&meta)?);
                } else if meta.path.is_ident("description") {
                    container.description = Some(string(&meta)?);
                } else if meta.path.is_ident("example") {
                    container.example = Some(example(&meta)?);
                } else if meta.path.is_ident("deprecated") {
                    container.deprecated = true;
                } else {
                    return Err(meta.error("expected `rename`, `description`, `example`, or `deprecated`"));
                }
                Ok(())
            })?;
        } else if attr.path().is_ident("validate") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("anyone") {
                    container.access = Some(quote!(::openapi::__private::Access::Anyone));
                } else if meta.path.is_ident("authenticated") {
                    container.access = Some(quote!(::openapi::__private::Access::Authenticated));
                } else if meta.path.is_ident("authorize") {
                    container.access = Some(quote!(::openapi::__private::Access::Authorized));
                    skip(&meta)?;
                } else {
                    skip(&meta)?;
                }
                Ok(())
            })?;
        }
    }

    Ok(container)
}

pub fn field(attrs: &[Attribute]) -> syn::Result<Field> {
    let mut field = Field {
        description: docs(attrs),
        deprecated: deprecated(attrs),
        ..Field::default()
    };

    for attr in attrs {
        if attr.path().is_ident("serde") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("rename") {
                    field.rename = renames(&meta)?;
                } else if meta.path.is_ident("skip") {
                    field.skip_serializing = true;
                    field.skip_deserializing = true;
                } else if meta.path.is_ident("skip_serializing") {
                    field.skip_serializing = true;
                } else if meta.path.is_ident("skip_deserializing") {
                    field.skip_deserializing = true;
                } else if meta.path.is_ident("skip_serializing_if") {
                    field.skip_serializing_if = true;
                    skip(&meta)?;
                } else if meta.path.is_ident("default") {
                    field.default = true;
                    skip(&meta)?;
                } else if meta.path.is_ident("flatten") {
                    field.flatten = true;
                } else if meta.path.is_ident("with") {
                    field.serialize_with = true;
                    field.deserialize_with = true;
                    skip(&meta)?;
                } else if meta.path.is_ident("serialize_with") {
                    field.serialize_with = true;
                    skip(&meta)?;
                } else if meta.path.is_ident("deserialize_with") {
                    field.deserialize_with = true;
                    skip(&meta)?;
                } else {
                    skip(&meta)?;
                }
                Ok(())
            })?;
        } else if attr.path().is_ident("schema") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("with") || meta.path.is_ident("value_type") {
                    field.with = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("description") {
                    field.description = Some(string(&meta)?);
                } else if meta.path.is_ident("example") {
                    field.example = Some(example(&meta)?);
                } else if meta.path.is_ident("format") {
                    field.format = Some(string(&meta)?);
                } else if meta.path.is_ident("deprecated") {
                    field.deprecated = true;
                } else if meta.path.is_ident("nullable") {
                    field.nullable = true;
                } else if meta.path.is_ident("skip") {
                    field.skip_serializing = true;
                    field.skip_deserializing = true;
                } else {
                    return Err(meta.error(
                        "expected `with`, `description`, `example`, `format`, `deprecated`, `nullable`, or `skip`",
                    ));
                }
                Ok(())
            })?;
        } else if attr.path().is_ident("validate") {
            attr.parse_nested_meta(|meta| {
                field.rules.push(rule(&meta)?);
                Ok(())
            })?;
        }
    }

    Ok(field)
}

pub fn variant(attrs: &[Attribute]) -> syn::Result<Variant> {
    let mut variant = Variant {
        description: docs(attrs),
        deprecated: deprecated(attrs),
        ..Variant::default()
    };

    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                variant.rename = renames(&meta)?;
            } else if meta.path.is_ident("rename_all") {
                variant.rename_all = rename_all(&meta)?;
            } else if meta.path.is_ident("skip") {
                variant.skip_serializing = true;
                variant.skip_deserializing = true;
            } else if meta.path.is_ident("skip_serializing") {
                variant.skip_serializing = true;
            } else if meta.path.is_ident("skip_deserializing") {
                variant.skip_deserializing = true;
            } else if meta.path.is_ident("untagged") {
                variant.untagged = true;
            } else if meta.path.is_ident("other") {
                variant.other = true;
            } else {
                skip(&meta)?;
            }
            Ok(())
        })?;
    }

    Ok(variant)
}

trait ParseType {
    fn parse_type(&self) -> syn::Result<Type>;
}

impl ParseType for String {
    fn parse_type(&self) -> syn::Result<Type> {
        syn::parse_str(self)
    }
}

fn string(meta: &ParseNestedMeta) -> syn::Result<String> {
    Ok(meta.value()?.parse::<LitStr>()?.value())
}

fn example(meta: &ParseNestedMeta) -> syn::Result<TokenStream> {
    let value: Expr = meta.value()?.parse()?;
    Ok(quote!(::openapi::__private::serde_json::json!(#value)))
}

fn renames(meta: &ParseNestedMeta) -> syn::Result<Renames> {
    if meta.input.peek(Token![=]) {
        let name = string(meta)?;
        return Ok(Renames {
            serialize: Some(name.clone()),
            deserialize: Some(name),
        });
    }

    let mut renames = Renames::default();
    meta.parse_nested_meta(|nested| {
        if nested.path.is_ident("serialize") {
            renames.serialize = Some(string(&nested)?);
        } else if nested.path.is_ident("deserialize") {
            renames.deserialize = Some(string(&nested)?);
        } else {
            skip(&nested)?;
        }
        Ok(())
    })?;
    Ok(renames)
}

fn rename_all(meta: &ParseNestedMeta) -> syn::Result<RenameAll> {
    let case = |meta: &ParseNestedMeta| {
        let literal = meta.value()?.parse::<LitStr>()?;
        Case::parse(&literal.value()).ok_or_else(|| syn::Error::new_spanned(&literal, "unknown rename rule"))
    };

    if meta.input.peek(Token![=]) {
        let case = case(meta)?;
        return Ok(RenameAll {
            serialize: Some(case),
            deserialize: Some(case),
        });
    }

    let mut rename_all = RenameAll::default();
    meta.parse_nested_meta(|nested| {
        if nested.path.is_ident("serialize") {
            rename_all.serialize = Some(case(&nested)?);
        } else if nested.path.is_ident("deserialize") {
            rename_all.deserialize = Some(case(&nested)?);
        } else {
            skip(&nested)?;
        }
        Ok(())
    })?;
    Ok(rename_all)
}

fn skip(meta: &ParseNestedMeta) -> syn::Result<()> {
    if meta.input.peek(Token![=]) {
        meta.value()?.parse::<Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in meta.input);
        content.parse::<TokenStream>()?;
    }
    Ok(())
}

fn rule(meta: &ParseNestedMeta) -> syn::Result<TokenStream> {
    let name = meta
        .path
        .segments
        .last()
        .map(|segment| segment.ident.unraw().to_string())
        .unwrap_or_default();

    let args = if name == "each" {
        let mut rules = Vec::new();
        meta.parse_nested_meta(|nested| {
            let rule = rule(&nested)?;
            rules.push(quote!(::openapi::__private::Arg::Rule(&#rule)));
            Ok(())
        })?;
        rules
    } else if meta.input.peek(Token![=]) {
        vec![arg(&meta.value()?.parse()?)]
    } else if meta.input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in meta.input);
        Punctuated::<Expr, Token![,]>::parse_terminated(&content)?
            .iter()
            .map(arg)
            .collect()
    } else {
        Vec::new()
    };

    Ok(quote!(::openapi::__private::Rule { name: #name, args: &[#(#args),*] }))
}

fn arg(expr: &Expr) -> TokenStream {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => literal(lit, false),
        Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => match &*unary.expr {
            Expr::Lit(ExprLit { lit, .. }) => literal(lit, true),
            _ => quote!(::openapi::__private::Arg::Other),
        },
        Expr::Array(array) => {
            let items = array.elems.iter().map(arg);
            quote!(::openapi::__private::Arg::List(&[#(#items),*]))
        }
        Expr::Reference(reference) => arg(&reference.expr),
        Expr::Group(group) => arg(&group.expr),
        Expr::Paren(paren) => arg(&paren.expr),
        Expr::Path(path) => match path.path.get_ident() {
            Some(ident) => {
                let ident = ident.unraw().to_string();
                quote!(::openapi::__private::Arg::Ident(#ident))
            }
            None => quote!(::openapi::__private::Arg::Other),
        },
        Expr::Call(call) => {
            let Expr::Path(function) = &*call.func else {
                return quote!(::openapi::__private::Arg::Other);
            };
            let name = function
                .path
                .segments
                .last()
                .map(|segment| segment.ident.unraw().to_string())
                .unwrap_or_default();
            let args = call.args.iter().map(arg);
            quote!(::openapi::__private::Arg::Rule(&::openapi::__private::Rule { name: #name, args: &[#(#args),*] }))
        }
        _ => quote!(::openapi::__private::Arg::Other),
    }
}

fn literal(lit: &Lit, negative: bool) -> TokenStream {
    let sign: i128 = if negative { -1 } else { 1 };
    match lit {
        Lit::Int(int) => match int.base10_parse::<i128>() {
            Ok(value) => {
                let value = value * sign;
                quote!(::openapi::__private::Arg::Int(#value))
            }
            Err(_) => quote!(::openapi::__private::Arg::Other),
        },
        Lit::Float(float) => match float.base10_parse::<f64>() {
            Ok(value) => {
                let value = value * sign as f64;
                quote!(::openapi::__private::Arg::Float(#value))
            }
            Err(_) => quote!(::openapi::__private::Arg::Other),
        },
        Lit::Str(text) => {
            let value = text.value();
            quote!(::openapi::__private::Arg::Str(#value))
        }
        Lit::Bool(value) => {
            let value = value.value;
            quote!(::openapi::__private::Arg::Bool(#value))
        }
        _ => quote!(::openapi::__private::Arg::Other),
    }
}
