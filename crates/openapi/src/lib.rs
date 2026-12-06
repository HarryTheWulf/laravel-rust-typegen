//! Generate a complete OpenAPI document from a Laravel for Rust application.
//!
//! Derive [`Schema`] on the types requests and responses carry, mark handlers with
//! [`operation`], and run `openapi:generate`. Each handler's extractors become its parameters
//! and request body, its return type its responses, and `#[validate(..)]` rules become schema
//! constraints, so generators such as Kubb can write Zod schemas and typed clients from it.
//!
//! ```ignore
//! #[laravel::input]
//! #[derive(openapi::Schema)]
//! #[validate(anyone)]
//! pub struct NewIntake {
//!     #[validate(max_length(5000))]
//!     pub story: Option<String>,
//! }
//!
//! #[derive(Serialize, openapi::Schema)]
//! pub struct StartedIntake {
//!     id: Uuid,
//!     token: String,
//! }
//!
//! /// Start an intake.
//! #[openapi::operation]
//! pub async fn store(input: ValidRequest<NewIntake>) -> laravel::Result<Created<StartedIntake>> {
//!     // ...
//! }
//! ```

mod command;
mod config;
mod document;
mod downgrade;
mod endpoint;
mod generator;
mod impls;
mod json;
mod object;
mod rules;

use laravel::config::{Config as AppConfig, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use serde_json::Value;

pub use config::OpenApiConfig;
pub use document::{Document, OpenApi, Route, Version};
pub use endpoint::{Endpoint, PathParameter, RequestPart, ResponsePart};
pub use generator::{Generator, Mode};
pub use laravel_rust_openapi_macros::{Schema, operation};
pub use object::Object;

/// A type's JSON Schema in the OpenAPI document.
///
/// Derive it with `#[derive(openapi::Schema)]`. Named types become components that other schemas
/// reference, so a type shared by many responses is described once.
pub trait Schema {
    /// The component name, or `None` to write the schema inline wherever the type appears.
    fn name() -> Option<String> {
        None
    }

    /// The type's schema, with [`Generator::subschema`] for the types inside it.
    fn schema(generator: &mut Generator) -> Value;

    #[doc(hidden)]
    fn __optional(mode: Mode) -> bool {
        let _ = mode;
        false
    }

    #[doc(hidden)]
    fn __flatten(generator: &mut Generator, object: &mut Object, key: &str) {
        let _ = key;
        object.flatten(generator.inline::<Self>());
    }

    #[doc(hidden)]
    fn __access() -> Option<endpoint::Access> {
        None
    }
}

/// Loads [`OpenApiConfig`], registers the `openapi:generate` command, shares the [`OpenApi`] it
/// describes the API with, and regenerates the document when the local server starts.
///
/// ```ignore
/// providers.add(OpenApiServiceProvider::new(OpenApi::new().title("Artisan Lab")));
/// ```
#[derive(Debug, Clone, Default)]
pub struct OpenApiServiceProvider {
    openapi: OpenApi,
}

impl OpenApiServiceProvider {
    pub fn new(openapi: OpenApi) -> Self {
        Self { openapi }
    }
}

impl ServiceProvider for OpenApiServiceProvider {
    fn config(&self, config: &mut AppConfig, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.openapi.clone());
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        let config = laravel::config();

        if config.section::<OpenApiConfig>().auto && config.app.env.is_local() && starting_server() {
            command::generate_in_background();
        }

        Ok(())
    }
}

fn starting_server() -> bool {
    std::env::args_os().nth(1).is_none_or(|command| command == "serve")
}

#[doc(hidden)]
pub mod __private {
    pub use inventory;
    pub use serde_json;
    pub use serde_json::Value;

    pub use crate::endpoint::{
        Access, Body, DescribeNoRequest, DescribeNoResponse, DescribeRequest, DescribeResponse, Endpoint, Operation,
        Probe,
    };
    pub use crate::object::{
        Annotations, FieldSpec, Object, Tagging, annotate, any, null, one_of, string_enum, tuple, variant,
    };
    pub use crate::rules::{Arg, Rule};
}
