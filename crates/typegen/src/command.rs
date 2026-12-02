use std::path::Path;

use laravel::Application;
use laravel::config::Section;
use laravel::console::{Console, command};

use crate::{Manifest, TypegenConfig};

/// Write the routes and page props manifest that the Kubb adapter reads.
#[command("typegen:generate")]
pub async fn generate(
    /// Where to write the manifest, instead of `TYPEGEN_MANIFEST`.
    #[arg(long)]
    path: Option<String>,
    /// The module whose handlers become routes, instead of `TYPEGEN_HANDLERS`.
    #[arg(long)]
    handlers: Option<String>,
    config: Section<TypegenConfig>,
    app: &Application,
    console: &mut Console,
) -> laravel::Result<()> {
    let handlers = handlers.as_deref().unwrap_or(&config.handlers);
    let path = Path::new(path.as_deref().unwrap_or(&config.manifest));

    let manifest = Manifest::build(app.routes().iter(), handlers);
    let json = serde_json::to_string_pretty(&manifest)? + "\n";

    // Rewriting an identical manifest would wake every watcher for nothing.
    if std::fs::read_to_string(path).is_ok_and(|current| current == json) {
        console.info(format!("Manifest `{}` is up to date.", path.display()));
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, json)?;

    console.success(format!(
        "Wrote {} routes and {} pages to `{}`.",
        manifest.routes.len(),
        manifest.pages.len(),
        path.display()
    ));

    Ok(())
}
