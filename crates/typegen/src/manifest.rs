use std::collections::BTreeMap;

use laravel::routing::RouteInfo;
use schemars::generate::SchemaSettings;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use laravel::broadcast::Channels;

use crate::__private::{ChannelRegistrar, Entry, EntryKind, RouteModel};

/// Everything the frontend generator reads: routes, pages, and the JSON Schemas of their props.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub routes: Vec<Route>,
    /// Page component names mapped to the schema of their props.
    pub pages: BTreeMap<String, String>,
    /// The schema of the props every page shares.
    pub shared: Option<String>,
    /// Broadcast event names mapped to the schema of their payload.
    #[serde(default)]
    pub events: BTreeMap<String, String>,
    /// The private and presence channels registered with `typegen::channels!`.
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// JSON Schema 2020-12 definitions, referenced as `#/$defs/{name}`.
    pub schemas: Map<String, Value>,
}

/// A broadcast channel pattern, such as `orders.{order}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub pattern: String,
    /// `private` or `presence`.
    pub kind: String,
    pub parameters: Vec<String>,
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
    /// The domain's parameters, then the URI's.
    pub parameters: Vec<Parameter>,
}

/// A `{parameter}` in a route's URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub optional: bool,
    /// Whether the parameter captures the rest of the path, as `{*path}` does.
    pub wildcard: bool,
    /// The field a model passed in its place is read from: the route's `{post:slug}`, else the
    /// `route_key` of a model registered with `typegen::models!`.
    pub key: Option<String>,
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
        let mut events = BTreeMap::new();

        for entry in inventory::iter::<Entry> {
            let (name, _) = (entry.schema)(&mut generator);

            match entry.kind {
                EntryKind::Page(component) => {
                    pages.insert(component.to_owned(), name);
                }
                EntryKind::Shared => shared = Some(name),
                EntryKind::Event(event) => {
                    events.insert(event.to_owned(), name);
                }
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
            events,
            channels: channels(),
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
            parameters: domain
                .iter()
                .flat_map(|domain| parameters(domain))
                .chain(parameters(uri))
                .map(with_model_key)
                .collect(),
            domain,
        })
    }
}

/// Every channel pattern the `typegen::channels!` registrars declare.
fn channels() -> Vec<Channel> {
    let mut channels = Channels::default();

    for registrar in inventory::iter::<ChannelRegistrar> {
        (registrar.register)(&mut channels);
    }

    let mut channels = channel_patterns(&format!("{channels:?}"));
    channels.sort_by(|a, b| a.pattern.cmp(&b.pattern));
    channels
}

/// `Channels` keeps its patterns private and lists them only in its `Debug` output, as
/// `routes: [(Private, "orders.{order}"), ...]`. Channel patterns can't contain quotes.
fn channel_patterns(debug: &str) -> Vec<Channel> {
    let mut channels = Vec::new();

    for (variant, kind) in [("Private", "private"), ("Presence", "presence")] {
        let marker = format!("({variant}, \"");

        for (start, _) in debug.match_indices(&marker) {
            let rest = &debug[start + marker.len()..];
            let Some(end) = rest.find('"') else { continue };
            let pattern = &rest[..end];

            channels.push(Channel {
                pattern: pattern.to_owned(),
                kind: kind.to_owned(),
                parameters: parameters(pattern)
                    .into_iter()
                    .map(|parameter| parameter.name)
                    .collect(),
            });
        }
    }

    channels
}

/// Route model binding finds `{post}` by `Post`'s `route_key`, so a registered `Post` names the key.
fn with_model_key(mut parameter: Parameter) -> Parameter {
    if parameter.key.is_none() && !parameter.wildcard {
        parameter.key = inventory::iter::<RouteModel>
            .into_iter()
            .find(|model| snake_case(model.name) == parameter.name)
            .map(|model| model.route_key.to_owned());
    }

    parameter
}

fn snake_case(name: &str) -> String {
    let mut snake = String::new();

    for (index, character) in name.char_indices() {
        if character.is_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }

    snake
}

fn parameters(uri: &str) -> Vec<Parameter> {
    uri.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .map(|name| {
            let wildcard = name.starts_with('*');
            let optional = name.ends_with('?');
            let name = name.trim_start_matches('*').trim_end_matches('?');
            let (name, key) = name
                .split_once(':')
                .map_or((name, None), |(name, key)| (name, Some(key)));

            Parameter {
                name: name.to_owned(),
                optional,
                wildcard,
                key: key.map(str::to_owned),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_channel_patterns_from_debug_output() {
        let mut channels = Channels::default();
        channels.private("orders.{order}", async || true);
        channels.presence("rooms.{room}", async || None::<laravel::broadcast::Member>);

        let patterns = channel_patterns(&format!("{channels:?}"));

        assert_eq!(
            patterns,
            vec![
                Channel {
                    pattern: "orders.{order}".into(),
                    kind: "private".into(),
                    parameters: vec!["order".into()],
                },
                Channel {
                    pattern: "rooms.{room}".into(),
                    kind: "presence".into(),
                    parameters: vec!["room".into()],
                },
            ]
        );
    }

    #[test]
    fn domain_parameters_come_before_uri_parameters() {
        let route = Route::from_handler(
            "app::http::handlers::teams::show",
            vec!["GET".into()],
            "/teams/{team}",
            Some("{account}.example.com".into()),
            "app::http::handlers::",
        )
        .unwrap();

        let names: Vec<_> = route
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        assert_eq!(names, ["account", "team"]);
    }

    #[test]
    fn it_snake_cases_model_names() {
        assert_eq!(snake_case("BlogPost"), "blog_post");
        assert_eq!(snake_case("User"), "user");
    }

    #[test]
    fn it_reads_uri_parameters() {
        assert_eq!(
            parameters("/posts/{post:slug}/files/{*path}/{page?}"),
            vec![
                Parameter {
                    name: "post".into(),
                    optional: false,
                    wildcard: false,
                    key: Some("slug".into()),
                },
                Parameter {
                    name: "path".into(),
                    optional: false,
                    wildcard: true,
                    key: None,
                },
                Parameter {
                    name: "page".into(),
                    optional: true,
                    wildcard: false,
                    key: None,
                },
            ]
        );
    }
}
