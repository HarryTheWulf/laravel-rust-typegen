//! Export a Laravel for Rust application's routes and Inertia page props to TypeScript.
//!
//! Derive [`Page`] on a page's props, [`SharedProps`] on the props every page shares, and
//! [`Export`] on any other type the frontend needs, then run `typegen:generate` to write a
//! manifest that the `kubb-adapter-laravel-rust` npm package turns into TypeScript.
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
mod manifest;

use laravel::config::{Config as AppConfig, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use schemars::JsonSchema;
use serde::Serialize;

pub use config::TypegenConfig;
pub use laravel_rust_typegen_macros::{Export, Page, SharedProps};
pub use manifest::{Manifest, Parameter, Route};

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

/// Loads [`TypegenConfig`] and registers the `typegen:generate` command.
pub struct TypegenServiceProvider;

impl ServiceProvider for TypegenServiceProvider {
    fn config(&self, config: &mut AppConfig, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}

#[doc(hidden)]
pub mod __private {
    pub use inventory;
    use schemars::{JsonSchema, Schema, SchemaGenerator};

    pub struct Entry {
        pub kind: EntryKind,
        pub schema: fn(&mut SchemaGenerator) -> (String, Schema),
    }

    pub enum EntryKind {
        Page(&'static str),
        Shared,
        Export,
    }

    inventory::collect!(Entry);

    pub fn schema_of<T: JsonSchema>(generator: &mut SchemaGenerator) -> (String, Schema) {
        (T::schema_name().into_owned(), generator.subschema_for::<T>())
    }
}
