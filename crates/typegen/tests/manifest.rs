use schemars::JsonSchema;
use serde::Serialize;
use typegen::{Manifest, Page, Route, Typegen};

#[derive(Serialize, JsonSchema, typegen::Page)]
#[serde(rename_all = "camelCase")]
struct UsersShowProps {
    user: User,
    tab: Option<String>,
}

#[derive(Serialize, JsonSchema, typegen::Page)]
#[page("errors/NotFound")]
struct Missing {}

#[derive(Serialize, JsonSchema)]
struct User {
    id: u64,
}

#[derive(Serialize, JsonSchema, typegen::SharedProps)]
struct Shared {
    name: String,
}

#[derive(JsonSchema, typegen::Export)]
#[allow(dead_code)]
struct StoreUser {
    email: String,
}

#[derive(laravel::event::Event, typegen::BroadcastEvent)]
#[event(broadcast(private = "orders.{order_id}", name = "order.shipped"))]
#[allow(dead_code)]
struct OrderShipped {
    pub order_id: u64,
    #[event(rename = "tracking")]
    pub tracking_number: Option<String>,
    #[event(skip)]
    pub internal: String,
    secret: String,
}

fn channels(channel: &mut laravel::broadcast::Channels) {
    channel.private("orders.{order}", async || true);
}

typegen::channels!(channels);

fn route(handler: &str, uri: &str, handlers: &str) -> Option<Route> {
    Route::from_handler(handler, vec!["GET".into(), "HEAD".into()], uri, None, handlers)
}

#[test]
fn pages_take_their_component_from_the_type_or_the_attribute() {
    assert_eq!(UsersShowProps::COMPONENT, "UsersShow");
    assert_eq!(Missing::COMPONENT, "errors/NotFound");
}

#[test]
fn it_generates_types_from_a_laravel_application() {
    async fn missing() -> laravel::inertia::Page {
        typegen::render(Missing {})
    }

    let app = laravel::Application::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/missing", missing);
            });
        })
        .create();
    let manifest = Manifest::build(
        app.routes().iter(),
        concat!(module_path!(), "::it_generates_types_from_a_laravel_application::"),
    );
    assert!(manifest.routes.iter().any(|route| route.name == "missing"));

    let output = Typegen::default().generate(&manifest).unwrap();
    assert!(
        output
            .files
            .iter()
            .any(|file| file.path == "pages.ts" && file.source.contains("errors/NotFound"))
    );
}

#[test]
fn it_collects_every_derived_type() {
    let manifest = Manifest::build([], "app::http::handlers::");

    assert_eq!(manifest.pages["UsersShow"], "UsersShowProps");
    assert_eq!(manifest.pages["errors/NotFound"], "Missing");
    assert_eq!(manifest.shared.as_deref(), Some("Shared"));
    assert!(manifest.schemas.contains_key("User"));
    assert!(manifest.schemas.contains_key("StoreUser"));

    // Props are serialized, so an `Option` is always present as `null`.
    let required = &manifest.schemas["UsersShowProps"]["required"];
    assert!(required.as_array().unwrap().iter().any(|field| field == "tab"));
}

#[test]
fn it_exports_broadcast_events_and_channels() {
    let manifest = Manifest::build([], "app::http::handlers::");

    assert_eq!(manifest.events["order.shipped"], "OrderShipped");

    let payload = &manifest.schemas["OrderShipped"];
    let mut keys: Vec<_> = payload["properties"].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["order_id", "tracking"]);
    assert_eq!(payload["required"].as_array().unwrap().len(), 2);

    assert_eq!(manifest.channels.len(), 1);
    assert_eq!(manifest.channels[0].pattern, "orders.{order}");
    assert_eq!(manifest.channels[0].kind, "private");
    assert_eq!(manifest.channels[0].parameters, ["order"]);
}

#[test]
fn it_names_routes_after_handlers_under_the_prefix() {
    let handler = "app::http::handlers::users::posts::index";

    let users = route(handler, "/users/{user}/posts", "app::http::handlers::").unwrap();
    assert_eq!(users.name, "users.posts.index");
    assert_eq!(users.parameters[0].name, "user");

    let custom = route(handler, "/users/{user}/posts", "app::http::").unwrap();
    assert_eq!(custom.name, "handlers.users.posts.index");

    assert!(route("app::routes::api::routes::{{closure}}", "/api/version", "app::").is_none());
    assert!(route("view about", "/about", "").is_none());
}
