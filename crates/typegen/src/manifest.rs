use std::collections::BTreeMap;

use laravel::routing::RouteInfo;
use schemars::generate::SchemaSettings;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::__private::{Entry, EntryKind};

/// Everything the frontend generator reads: routes, pages, and the JSON Schemas of their props.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub routes: Vec<Route>,
    /// Page component names mapped to the schema of their props.
    pub pages: BTreeMap<String, String>,
    /// The schema of the props every page shares.
    pub shared: Option<String>,
    /// JSON Schema 2020-12 definitions, referenced as `#/$defs/{name}`.
    pub schemas: Map<String, Value>,
}

/// A route the frontend can call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    /// The handler path relative to the handlers module, such as `users.show`.
    pub name: String,
    pub handler: String,
    pub methods: Vec<String>,
    pub uri: String,
    pub domain: Option<String>,
    pub parameters: Vec<Parameter>,
}

/// A `{parameter}` in a route's URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub optional: bool,
    /// Whether the parameter captures the rest of the path, as `{*path}` does.
    pub wildcard: bool,
}

impl Manifest {
    pub const VERSION: u32 = 1;

    /// Build the manifest from the application's routes and every derived type.
    ///
    /// `handlers` is the module prefix stripped from handler paths to name routes, such as
    /// `app::http::handlers::`. Routes outside it, such as closures, are left out.
    pub fn build<'a>(routes: impl IntoIterator<Item = &'a RouteInfo>, handlers: &str) -> Self {
        // Props travel from Rust to the browser, so `Option` fields are always present, as `null`.
        let mut generator = SchemaSettings::draft2020_12().for_serialize().into_generator();
        let mut pages = BTreeMap::new();
        let mut shared = None;

        for entry in inventory::iter::<Entry> {
            let (name, _) = (entry.schema)(&mut generator);

            match entry.kind {
                EntryKind::Page(component) => {
                    pages.insert(component.to_owned(), name);
                }
                EntryKind::Shared => shared = Some(name),
                EntryKind::Export => {}
            }
        }

        let mut routes: Vec<Route> = routes
            .into_iter()
            .filter_map(|route| Route::from_info(route, handlers))
            .collect();
        routes.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.uri.cmp(&b.uri)));

        let schemas = generator
            .take_definitions(true)
            .into_iter()
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .collect();

        Self {
            version: Self::VERSION,
            routes,
            pages,
            shared,
            schemas,
        }
    }
}

impl Route {
    fn from_info(route: &RouteInfo, handlers: &str) -> Option<Self> {
        Self::from_handler(
            &route.handler,
            route.methods.clone(),
            &route.uri,
            route.domain.clone(),
            handlers,
        )
    }

    /// The route for `handler`, named after its path under the `handlers` prefix, or `None` for a
    /// handler outside it, a closure, or a route without a handler such as `view about`.
    pub fn from_handler(
        handler: &str,
        methods: Vec<String>,
        uri: &str,
        domain: Option<String>,
        handlers: &str,
    ) -> Option<Self> {
        let path = handler.strip_prefix(handlers)?;

        if path.is_empty() || path.contains('{') || path.contains(' ') {
            return None;
        }

        Some(Self {
            name: path.split("::").collect::<Vec<_>>().join("."),
            handler: handler.to_owned(),
            methods,
            uri: uri.to_owned(),
            domain,
            parameters: parameters(uri),
        })
    }
}

fn parameters(uri: &str) -> Vec<Parameter> {
    uri.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .map(|name| {
            let wildcard = name.starts_with('*');
            let optional = name.ends_with('?');
            let name = name.trim_start_matches('*').trim_end_matches('?');

            Parameter {
                name: name.to_owned(),
                optional,
                wildcard,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_uri_parameters() {
        assert_eq!(
            parameters("/posts/{post}/files/{*path}/{page?}"),
            vec![
                Parameter {
                    name: "post".into(),
                    optional: false,
                    wildcard: false
                },
                Parameter {
                    name: "path".into(),
                    optional: false,
                    wildcard: true
                },
                Parameter {
                    name: "page".into(),
                    optional: true,
                    wildcard: false
                },
            ]
        );
    }
}
