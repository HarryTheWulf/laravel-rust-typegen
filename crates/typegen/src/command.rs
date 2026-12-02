use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::{Manifest, Typegen, TypegenConfig};

/// Write TypeScript types, route functions, and the Inertia page map.
#[command("typegen:generate")]
pub async fn generate(
    /// The folder to write to, instead of `TYPEGEN_OUTPUT`.
    #[arg(long)]
    output: Option<String>,
    /// The module whose handlers become routes, instead of `TYPEGEN_HANDLERS`.
    #[arg(long)]
    handlers: Option<String>,
    /// Also write the manifest the TypeScript is generated from, as JSON, to this file.
    #[arg(long)]
    manifest: Option<String>,
    /// Fail instead of writing when the TypeScript is out of date, such as in CI.
    #[arg(long)]
    check: bool,
    config: Section<TypegenConfig>,
    typegen: Inject<Typegen>,
    app: &Application,
    console: &mut Console,
) -> laravel::Result<()> {
    let root = PathBuf::from(output.as_deref().unwrap_or(&config.output));
    let built = Manifest::build(app.routes().iter(), handlers.as_deref().unwrap_or(&config.handlers));

    if let Some(path) = manifest {
        write_if_changed(Path::new(&path), &(serde_json::to_string_pretty(&built)? + "\n"))?;
    }

    let generated = typegen.generate(&built)?;

    for warning in &generated.warnings {
        console.warn(warning.clone());
    }

    let stale = stale_files(&root, typegen.banner_text(), &generated.files);

    if check {
        let changed: Vec<String> = generated
            .files
            .iter()
            .filter(|file| std::fs::read_to_string(root.join(&file.path)).ok().as_deref() != Some(file.source.as_str()))
            .map(|file| file.path.clone())
            .chain(stale.iter().map(|path| path.display().to_string()))
            .collect();

        if changed.is_empty() {
            console.success("The TypeScript is up to date.");
            return Ok(());
        }

        return Err(laravel::Error::msg(format!(
            "The TypeScript is out of date: {}. Run `typegen:generate`.",
            changed.join(", ")
        )));
    }

    let mut written = 0;
    for file in &generated.files {
        if write_if_changed(&root.join(&file.path), &file.source)? {
            written += 1;
        }
    }

    for path in &stale {
        std::fs::remove_file(path)?;
    }

    if written > 0
        && let Some(format) = typegen.format_command()
    {
        let status = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{format} {}", root.display()))
            .status()?;
        if !status.success() {
            console.warn(format!("`{format}` exited with {status}."));
        }
    }

    console.success(format!(
        "Generated {} files in `{}` ({written} changed, {} removed).",
        generated.files.len(),
        root.display(),
        stale.len()
    ));

    Ok(())
}

/// Writes `contents` unless the file already holds them, since rewriting an identical file would
/// wake every watcher for nothing.
fn write_if_changed(path: &Path, contents: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == contents) {
        return Ok(false);
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, contents)?;
    Ok(true)
}

/// Files under `root` that an earlier run generated, recognized by the banner, and this run
/// didn't.
fn stale_files(root: &Path, banner: &str, files: &[crate::generate::GeneratedFile]) -> Vec<PathBuf> {
    let generated: BTreeSet<PathBuf> = files.iter().map(|file| root.join(&file.path)).collect();
    let mut stale = Vec::new();
    let mut folders = vec![root.to_path_buf()];

    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };

        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "ts")
                && !generated.contains(&path)
                && std::fs::read_to_string(&path).is_ok_and(|source| source.starts_with(banner.trim_end()))
            {
                stale.push(path);
            }
        }
    }

    stale.sort();
    stale
}

/// Runs `typegen:generate` in a separate process of the same, already built, binary, so the server
/// starts without waiting for it.
pub(crate) fn generate_in_background() {
    let spawned = std::env::current_exe().and_then(|program| {
        std::process::Command::new(program)
            .arg("typegen:generate")
            .stdin(std::process::Stdio::null())
            .spawn()
    });

    match spawned {
        // Waiting on another thread reaps the process when it exits.
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("typegen: couldn't regenerate the TypeScript: {error}"),
    }
}
