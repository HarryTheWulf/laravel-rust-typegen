use std::collections::BTreeSet;

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::visit::Visit;
use syn::visit_mut::VisitMut;
use syn::{Expr, ExprLit, FnArg, ItemFn, Lit, LitInt, LitStr, ReturnType, Token, Type};

use crate::attrs::docs;

#[derive(Default)]
pub struct Options {
    summary: Option<String>,
    description: Option<String>,
    operation_id: Option<String>,
    tags: Vec<String>,
    deprecated: bool,
    hidden: bool,
    responses: Vec<(u16, Option<String>)>,
    body: Option<Type>,
    response: Option<Type>,
}

impl Options {
    pub fn parse(&mut self, meta: ParseNestedMeta) -> syn::Result<()> {
        if meta.path.is_ident("summary") {
            self.summary = Some(meta.value()?.parse::<LitStr>()?.value());
        } else if meta.path.is_ident("description") {
            self.description = Some(meta.value()?.parse::<LitStr>()?.value());
        } else if meta.path.is_ident("operation_id") || meta.path.is_ident("id") {
            self.operation_id = Some(meta.value()?.parse::<LitStr>()?.value());
        } else if meta.path.is_ident("tag") {
            self.tags.push(meta.value()?.parse::<LitStr>()?.value());
        } else if meta.path.is_ident("tags") {
            let content;
            syn::parenthesized!(content in meta.input);
            for tag in syn::punctuated::Punctuated::<LitStr, Token![,]>::parse_terminated(&content)? {
                self.tags.push(tag.value());
            }
        } else if meta.path.is_ident("deprecated") {
            self.deprecated = true;
        } else if meta.path.is_ident("skip") || meta.path.is_ident("hidden") {
            self.hidden = true;
        } else if meta.path.is_ident("body") || meta.path.is_ident("request") {
            self.body = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("response") {
            self.response = Some(meta.value()?.parse()?);
        } else {
            return Err(meta.error(
                "expected `summary`, `description`, `operation_id`, `tag`, `tags`, `deprecated`, `skip`, `body`, \
                 `response`, or `responses`",
            ));
        }
        Ok(())
    }
}

pub fn parse_options(args: TokenStream) -> syn::Result<Options> {
    let mut options = Options::default();
    let parser = syn::meta::parser(|meta| {
        if meta.path.is_ident("responses") {
            let content;
            syn::parenthesized!(content in meta.input);
            while !content.is_empty() {
                let status: LitInt = content.parse()?;
                let description = if content.peek(Token![=]) {
                    content.parse::<Token![=]>()?;
                    Some(content.parse::<LitStr>()?.value())
                } else {
                    None
                };
                options.responses.push((status.base10_parse()?, description));
                if content.is_empty() {
                    break;
                }
                content.parse::<Token![,]>()?;
            }
            Ok(())
        } else {
            options.parse(meta)
        }
    });
    syn::parse::Parser::parse2(parser, args)?;
    Ok(options)
}

pub fn expand(options: Options, function: ItemFn) -> syn::Result<TokenStream> {
    let name = function.sig.ident.unraw().to_string();

    let docs = docs(&function.attrs);
    let (doc_summary, doc_description) = match docs.as_deref() {
        Some(docs) => match docs.split_once("\n\n") {
            Some((summary, description)) => (Some(summary.replace('\n', " ")), Some(description.trim().to_owned())),
            None => (Some(docs.replace('\n', " ")), None),
        },
        None => (None, None),
    };
    let summary = option_str(options.summary.or(doc_summary));
    let description = option_str(options.description.or(doc_description));
    let operation_id = option_str(options.operation_id);
    let tags = &options.tags;
    let deprecated = options.deprecated || function.attrs.iter().any(|attr| attr.path().is_ident("deprecated"));
    let hidden = options.hidden;

    let mut statuses = BTreeSet::new();
    let mut aborts = Aborts(&mut statuses);
    aborts.visit_block(&function.block);
    let mut responses: Vec<TokenStream> = statuses
        .into_iter()
        .filter(|status| !options.responses.iter().any(|(declared, _)| declared == status))
        .map(|status| quote!((#status, ::std::option::Option::None)))
        .collect();
    responses.extend(options.responses.iter().map(|(status, description)| {
        let description = option_str(description.clone());
        quote!((#status, #description))
    }));

    let mut probes = Vec::new();
    for input in &function.sig.inputs {
        let FnArg::Typed(argument) = input else { continue };
        let Some(ty) = probe_type(&argument.ty) else { continue };
        probes.push(quote!((&::openapi::__private::Probe::<#ty>::new()).describe_request(endpoint);));
    }
    if let Some(body) = &options.body {
        let body = staticize(body);
        probes.push(quote!((&::openapi::__private::Probe::<::openapi::__private::Body<#body>>::new()).describe_request(endpoint);));
    }

    let output = match (&options.response, &function.sig.output) {
        (Some(response), _) => Some(staticize(response)),
        (None, ReturnType::Default) => Some(syn::parse_quote!(())),
        (None, ReturnType::Type(_, ty)) => probe_type(ty),
    };
    if let Some(output) = output {
        probes.push(quote!((&::openapi::__private::Probe::<#output>::new()).describe_response(endpoint);));
    }

    Ok(quote! {
        #function

        const _: () = {
            #[allow(unused_imports)]
            use ::openapi::__private::{DescribeNoRequest as _, DescribeNoResponse as _, DescribeRequest as _, DescribeResponse as _};

            fn describe(endpoint: &mut ::openapi::__private::Endpoint<'_>) {
                #(#probes)*
            }

            ::openapi::__private::inventory::submit! {
                ::openapi::__private::Operation {
                    handler: ::std::concat!(::std::module_path!(), "::", #name),
                    summary: #summary,
                    description: #description,
                    operation_id: #operation_id,
                    tags: &[#(#tags),*],
                    deprecated: #deprecated,
                    hidden: #hidden,
                    responses: &[#(#responses),*],
                    describe,
                }
            }
        };
    })
}

fn option_str(value: Option<String>) -> TokenStream {
    match value {
        Some(value) => quote!(::std::option::Option::Some(#value)),
        None => quote!(::std::option::Option::None),
    }
}

fn probe_type(ty: &Type) -> Option<Type> {
    if contains_impl_trait(ty) {
        return None;
    }
    Some(staticize(ty))
}

fn contains_impl_trait(ty: &Type) -> bool {
    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_type_impl_trait(&mut self, _: &'ast syn::TypeImplTrait) {
            self.0 = true;
        }
    }
    let mut finder = Finder(false);
    finder.visit_type(ty);
    finder.0
}

fn staticize(ty: &Type) -> Type {
    struct Lifetimes;
    impl VisitMut for Lifetimes {
        fn visit_lifetime_mut(&mut self, lifetime: &mut syn::Lifetime) {
            *lifetime = syn::Lifetime::new("'static", lifetime.span());
        }

        fn visit_type_reference_mut(&mut self, reference: &mut syn::TypeReference) {
            reference.lifetime = Some(syn::Lifetime::new("'static", proc_macro2::Span::call_site()));
            self.visit_type_mut(&mut reference.elem);
        }
    }
    let mut ty = ty.clone();
    Lifetimes.visit_type_mut(&mut ty);
    ty
}

struct Aborts<'a>(&'a mut BTreeSet<u16>);

const ABORTS: [&str; 5] = ["abort", "or_abort", "abort_if", "abort_unless", "or_abort_with"];

impl Aborts<'_> {
    fn collect<'e>(&mut self, args: impl IntoIterator<Item = &'e Expr>) {
        for arg in args {
            if let Expr::Lit(ExprLit { lit: Lit::Int(int), .. }) = arg
                && let Ok(status) = int.base10_parse::<u16>()
                && (400..=599).contains(&status)
            {
                self.0.insert(status);
            }
        }
    }
}

impl<'ast> Visit<'ast> for Aborts<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(path) = &*call.func
            && path
                .path
                .segments
                .last()
                .is_some_and(|segment| ABORTS.contains(&segment.ident.to_string().as_str()))
        {
            self.collect(&call.args);
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if ABORTS.contains(&call.method.to_string().as_str()) {
            self.collect(&call.args);
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.segments.last().is_some_and(|segment| {
            segment.ident == "abort" || segment.ident == "abort_if" || segment.ident == "abort_unless"
        }) && let Ok(args) = mac.parse_body_with(syn::punctuated::Punctuated::<Expr, Token![,]>::parse_terminated)
        {
            self.collect(&args);
        }
    }
}
