//! Export a Laravel for Rust application's routes and Inertia page props to TypeScript.
//!
//! Derive [`Page`] on a page's props, [`SharedProps`] on the props every page shares, and
//! [`Export`] on any other type the frontend needs, [`BroadcastEvent`] on broadcast events, and
//! register broadcast channels with [`channels!`], then run `typegen:generate` to write
//! TypeScript types, route functions, and the Inertia page map. [`Typegen`] configures what is
//! written, and a [`Generator`](generate::Generator) adds your own files.
//!
//! ```ignore
//! use schemars::JsonSchema;
//! use serde::Serialize;
//!
//! #[derive(Serialize, JsonSchema, typegen::Page)]
//! #[serde(rename_all = "camelCase")]
//! pub struct WelcomeProps {
//!     pub laravel_version: &'static str,
//! }
//!
//! pub async fn show() -> Page {
//!     typegen::render(WelcomeProps { laravel_version: laravel::VERSION })
//! }
//! ```

mod command;
mod config;
pub mod generate;
mod manifest;
pub mod typescript;

use laravel::config::{Config as AppConfig, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use schemars::JsonSchema;
use serde::Serialize;

pub use config::TypegenConfig;
pub use generate::Typegen;
pub use laravel_rust_typegen_macros::{BroadcastEvent, Export, Page, SharedProps};
pub use manifest::{Channel, Manifest, Parameter, Route};

/// The props of an Inertia page component.
pub trait Page: Serialize + JsonSchema {
    /// The component the page renders, such as `users/Index`.
    const COMPONENT: &'static str;
}

/// The props every page shares, returned from `inertia::Middleware::share`.
pub trait SharedProps: Serialize + JsonSchema {}

/// A type exported to the frontend on its own, such as a form's request body.
pub trait Export: JsonSchema {}

/// Render the page whose props are `props`, so the component name always matches the type.
pub fn render<P: Page>(props: P) -> laravel::inertia::Page {
    laravel::inertia::render(P::COMPONENT, props)
}

/// Exports the channel patterns a `fn(&mut Channels)` registers, such as the `routes` function in
/// `src/routes/channels.rs`, so the frontend can build channel names.
///
/// ```ignore
/// pub fn routes(channel: &mut Channels) {
///     channel.private("orders.{order}", async || true);
/// }
///
/// typegen::channels!(routes);
/// ```
#[macro_export]
macro_rules! channels {
    ($register:path) => {
        $crate::__private::inventory::submit! {
            $crate::__private::ChannelRegistrar { register: $register }
        }
    };
}

/// Registers models whose `route_key` names the field a route parameter reads from a model passed
/// in its place, so `users.show({ user })` finds `{user}` by the same field route model binding
/// does. Parameters of unregistered models read `id`, and `{post:slug}` always reads `slug`.
///
/// ```ignore
/// typegen::models!(User, Post);
/// ```
#[macro_export]
macro_rules! models {
    ($($model:ty),+ $(,)?) => {
        $(
            $crate::__private::inventory::submit! {
                $crate::__private::RouteModel {
                    name: ::std::stringify!($model),
                    route_key: <$model as ::laravel::model::Model>::META.route_key,
                }
            }
        )+
    };
}

/// Loads [`TypegenConfig`], registers the `typegen:generate` command, shares the [`Typegen`] it
/// runs, and regenerates the TypeScript when the local server starts.
///
/// ```ignore
/// providers.add(TypegenServiceProvider::new(
///     Typegen::new().with(Routes::new().path("actions")),
/// ));
/// ```
#[derive(Debug, Clone, Default)]
pub struct TypegenServiceProvider {
    typegen: Typegen,
}

impl TypegenServiceProvider {
    pub fn new(typegen: Typegen) -> Self {
        Self { typegen }
    }
}

impl ServiceProvider for TypegenServiceProvider {
    fn config(&self, config: &mut AppConfig, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.typegen.clone());
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        let config = laravel::config();

        if config.section::<TypegenConfig>().auto && config.app.env.is_local() && starting_server() {
            command::generate_in_background();
        }

        Ok(())
    }
}

/// Every command boots the application, and running it without one serves it.
fn starting_server() -> bool {
    std::env::args_os().nth(1).is_none_or(|command| command == "serve")
}

#[doc(hidden)]
pub mod __private {
    pub use inventory;
    pub use laravel::broadcast::__Event;
    use laravel::broadcast::Channels;
    pub use schemars::{JsonSchema, Schema, SchemaGenerator};
    use serde_json::{Map, Value};

    pub struct Entry {
        pub kind: EntryKind,
        pub schema: fn(&mut SchemaGenerator) -> (String, Schema),
    }

    pub enum EntryKind {
        Page(&'static str),
        Shared,
        Export,
        /// A broadcast event, by the name it broadcasts under.
        Event(&'static str),
    }

    inventory::collect!(Entry);

    pub struct ChannelRegistrar {
        pub register: fn(&mut Channels),
    }

    inventory::collect!(ChannelRegistrar);

    pub struct RouteModel {
        /// The model's type name, which route model binding matches in snake case: `{blog_post}`.
        pub name: &'static str,
        pub route_key: &'static str,
    }

    inventory::collect!(RouteModel);

    /// Defines an object schema named `name` with every property required, as a broadcast payload
    /// always carries each of its fields, and returns a reference to it.
    pub fn object_schema(
        generator: &mut SchemaGenerator,
        name: &str,
        properties: Vec<(&str, Schema)>,
    ) -> (String, Schema) {
        let required: Vec<Value> = properties.iter().map(|(key, _)| Value::from(*key)).collect();
        let properties: Map<String, Value> = properties
            .into_iter()
            .map(|(key, schema)| (key.to_owned(), schema.to_value()))
            .collect();

        let schema = serde_json::json!({ "type": "object", "properties": properties, "required": required });
        generator.definitions_mut().insert(name.to_owned(), schema);

        (name.to_owned(), Schema::new_ref(format!("#/$defs/{name}")))
    }

    pub fn schema_of<T: JsonSchema>(generator: &mut SchemaGenerator) -> (String, Schema) {
        (T::schema_name().into_owned(), generator.subschema_for::<T>())
    }
}
