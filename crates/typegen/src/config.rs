use laravel::config::Section;

/// Where `typegen:generate` writes the TypeScript, which handlers become routes, and whether the
/// local server regenerates it when it starts.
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

    /// Regenerate the TypeScript in the background each time the server starts in the `local`
    /// environment, so a watcher that restarts it on Rust changes keeps the types current.
    #[env("TYPEGEN_AUTO", default = true)]
    pub auto: bool,
}
