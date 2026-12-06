use laravel::config::Section;

/// Where `openapi:generate` writes the document, which handlers become operations, and whether
/// the local server regenerates it when it starts.
#[derive(Debug, Clone, Section)]
pub struct OpenApiConfig {
    /// The file the document is written to.
    #[env("OPENAPI_OUTPUT", default = "openapi.json")]
    pub output: String,

    /// The module prefix whose handlers become operations, stripped to name them: with the
    /// default, `app::http::handlers::users::show` is `users.show`, with the id `usersShow`.
    #[env("OPENAPI_HANDLERS", default = "app::http::handlers::")]
    pub handlers: String,

    /// Regenerate the document in the background each time the server starts in the `local`
    /// environment.
    #[env("OPENAPI_AUTO", default = true)]
    pub auto: bool,
}
