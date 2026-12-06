use std::path::Path;

use laravel::Application;
use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::{OpenApi, OpenApiConfig};

/// Write the OpenAPI document of the application's routes.
#[command("openapi:generate")]
pub async fn generate(
    /// The file to write to, instead of `OPENAPI_OUTPUT`.
    #[arg(long)]
    output: Option<String>,
    /// The module whose handlers become operations, instead of `OPENAPI_HANDLERS`.
    #[arg(long)]
    handlers: Option<String>,
    /// Fail instead of writing when the document is out of date, such as in CI.
    #[arg(long)]
    check: bool,
    config: Section<OpenApiConfig>,
    openapi: Inject<OpenApi>,
    app: &Application,
    console: &mut Console,
) -> laravel::Result<()> {
    let path = output.unwrap_or_else(|| config.output.clone());
    let document = openapi.document(app.routes().iter(), handlers.as_deref().unwrap_or(&config.handlers));

    for warning in &document.warnings {
        console.warn(warning.clone());
    }

    let contents = serde_json::to_string_pretty(&document.json)? + "\n";
    let path = Path::new(&path);

    if check {
        if std::fs::read_to_string(path).ok().as_deref() == Some(contents.as_str()) {
            console.success("The OpenAPI document is up to date.");
            return Ok(());
        }
        return Err(laravel::Error::msg(format!(
            "`{}` is out of date. Run `openapi:generate`.",
            path.display()
        )));
    }

    if std::fs::read_to_string(path).is_ok_and(|current| current == contents) {
        console.success(format!("`{}` is up to date.", path.display()));
        return Ok(());
    }

    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, contents)?;

    let operations = document.json["paths"]
        .as_object()
        .map(|paths| {
            paths
                .values()
                .filter_map(|item| item.as_object())
                .map(|item| item.len())
                .sum::<usize>()
        })
        .unwrap_or_default();
    console.success(format!("Wrote {operations} operations to `{}`.", path.display()));

    Ok(())
}

/// Runs `openapi:generate` in a separate process of the same, already built, binary, so the
/// server starts without waiting for it.
pub(crate) fn generate_in_background() {
    let spawned = std::env::current_exe().and_then(|program| {
        std::process::Command::new(program)
            .arg("openapi:generate")
            .stdin(std::process::Stdio::null())
            .spawn()
    });

    match spawned {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("openapi: couldn't regenerate the document: {error}"),
    }
}
