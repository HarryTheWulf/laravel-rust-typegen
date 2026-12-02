use laravel::config::Section;

/// Where `typegen:generate` writes the TypeScript and which handlers become routes.
///
/// Override it from the environment, from `with_config` in `src/app.rs`, or per run with the
/// command's `--output` and `--handlers` options.
#[derive(Debug, Clone, Section)]
pub struct TypegenConfig {
    /// The folder the TypeScript is written to.
    #[env("TYPEGEN_OUTPUT", default = "resources/js/generated")]
    pub output: String,

    /// The module prefix whose handlers become routes, stripped to name them: with the default,
    /// `app::http::handlers::users::show` is named `users.show`.
    #[env("TYPEGEN_HANDLERS", default = "app::http::handlers::")]
    pub handlers: String,
}
