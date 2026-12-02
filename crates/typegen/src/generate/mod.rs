//! Turning a [`Manifest`] into TypeScript files.
//!
//! [`Typegen`] runs a list of [`Generator`]s over the manifest. The built-in ones are [`Routes`],
//! [`Pages`], [`Enums`], and [`Broadcast`], plus [`Types`], which writes the type every other
//! file imports. Configure them, swap one for your own, or add another:
//!
//! ```ignore
//! Typegen::new()
//!     .types(Types::new().format("date-time", "string"))
//!     .with(Routes::new().path("actions"))
//!     .without(Broadcast::NAME)
//!     .with(MyGenerator)
//! ```

mod broadcast;
mod enums;
mod pages;
mod routes;
mod types;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

pub use broadcast::Broadcast;
pub use enums::Enums;
pub use pages::Pages;
pub use routes::{RouteNamer, Routes};
pub use types::Types;

use crate::Manifest;
use crate::typescript::{Code, SyntaxError, validate};

/// Writes TypeScript files from the manifest.
///
/// ```ignore
/// struct Version;
///
/// impl Generator for Version {
///     fn name(&self) -> &str {
///         "version"
///     }
///
///     fn generate(&self, context: &mut Context) {
///         let mut code = Code::new();
///         code.line(format!("export const routes = {}", context.manifest().routes.len()));
///         context.emit("version.ts", code);
///     }
/// }
/// ```
pub trait Generator: Send + Sync + 'static {
    /// A unique name, which [`Typegen::with`] replaces and [`Typegen::without`] removes by.
    fn name(&self) -> &str;

    /// Emits files through `context`.
    fn generate(&self, context: &mut Context<'_>);
}

/// What a [`Generator`] reads from and writes to.
pub struct Context<'a> {
    manifest: &'a Manifest,
    types: &'a Types,
    import_extension: &'a str,
    files: Vec<GeneratedFile>,
    warnings: Vec<String>,
}

impl<'a> Context<'a> {
    pub fn manifest(&self) -> &'a Manifest {
        self.manifest
    }

    /// Writes `code` to `path`, relative to the output folder, with `/` between folders.
    pub fn emit(&mut self, path: impl Into<String>, code: Code) {
        self.files.push(GeneratedFile {
            path: path.into(),
            source: code.into_source(),
        });
    }

    /// Reports something the generator left out, which `typegen:generate` prints.
    pub fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    /// The file [`Types`] writes every schema to.
    pub fn types_path(&self) -> &str {
        self.types.file()
    }

    /// Collects the imports of the file at `path`.
    pub fn imports(&self, path: &str) -> Imports {
        Imports {
            file: path.to_owned(),
            types: self.types.file().to_owned(),
            extension: self.import_extension.to_owned(),
            declared: BTreeSet::new(),
            bindings: BTreeMap::new(),
        }
    }
}

/// The imports of one generated file, written at its top by [`write`](Self::write).
#[derive(Debug, Clone)]
pub struct Imports {
    file: String,
    types: String,
    extension: String,
    declared: BTreeSet<String>,
    /// Specifiers mapped to their bindings, each flagged `true` when it is a type.
    bindings: BTreeMap<String, BTreeSet<(bool, String)>>,
}

impl Imports {
    /// Names the file declares itself, which a schema type of the same name is imported around.
    pub fn declare(&mut self, names: impl IntoIterator<Item = impl Into<String>>) -> &mut Self {
        self.declared.extend(names.into_iter().map(Into::into));
        self
    }

    /// Imports the type of `schema`, and returns the name to refer to it by: the type's own, or
    /// `{name}Schema` when the file declares that name too.
    pub fn schema(&mut self, schema: &str) -> String {
        let name = Types::type_name(schema);
        let local = if self.declared.contains(&name) {
            format!("{name}Schema")
        } else {
            name.clone()
        };
        let binding = if local == name {
            name
        } else {
            format!("{name} as {local}")
        };

        self.add(&self.types.clone(), true, binding);
        local
    }

    /// Imports the value `name` from the generated file at `path`.
    pub fn value(&mut self, path: &str, name: impl Into<String>) -> &mut Self {
        self.add(path, false, name.into())
    }

    /// Imports the type `name` from the generated file at `path`.
    pub fn type_only(&mut self, path: &str, name: impl Into<String>) -> &mut Self {
        self.add(path, true, name.into())
    }

    /// The specifier that imports the generated file at `path` from this one.
    pub fn specifier(&self, path: &str) -> String {
        relative_specifier(&self.file, path, &self.extension)
    }

    fn add(&mut self, path: &str, is_type: bool, binding: String) -> &mut Self {
        let specifier = self.specifier(path);
        self.bindings.entry(specifier).or_default().insert((is_type, binding));
        self
    }

    /// Writes one import per file, then a blank line.
    pub fn write(&self, code: &mut Code) {
        for (specifier, bindings) in &self.bindings {
            let only_types = bindings.iter().all(|(is_type, _)| *is_type);
            let names: Vec<String> = bindings
                .iter()
                .map(|(is_type, name)| {
                    if *is_type && !only_types {
                        format!("type {name}")
                    } else {
                        name.clone()
                    }
                })
                .collect();
            let keyword = if only_types { "import type" } else { "import" };

            code.line(format!("{keyword} {{ {} }} from '{specifier}'", names.join(", ")));
        }

        if !self.bindings.is_empty() {
            code.blank();
        }
    }
}

/// The relative import specifier from the file `from` to the file `to`, both relative to the
/// output folder, with `.ts` swapped for `extension`.
pub fn relative_specifier(from: &str, to: &str, extension: &str) -> String {
    let from: Vec<&str> = from.split('/').collect();
    let to: Vec<&str> = to.trim_end_matches(".ts").split('/').collect();
    let from_dir = &from[..from.len() - 1];

    let common = from_dir.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut segments: Vec<&str> = vec![".."; from_dir.len() - common];
    segments.extend(&to[common..]);

    let path = segments.join("/");
    let path = if path.starts_with("..") {
        path
    } else {
        format!("./{path}")
    };

    path + extension
}

/// A file generation produced, relative to the output folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedFile {
    pub path: String,
    pub source: String,
}

/// The files and warnings of one generation.
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub files: Vec<GeneratedFile>,
    pub warnings: Vec<String>,
}

/// Generated TypeScript that doesn't parse, which is a bug in a generator.
#[derive(Debug, Clone)]
pub struct InvalidOutput {
    pub errors: Vec<(String, SyntaxError)>,
}

impl fmt::Display for InvalidOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "typegen generated invalid TypeScript:")?;
        for (path, error) in &self.errors {
            writeln!(f, "  {path}:{}:{}: {}", error.line, error.column, error.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for InvalidOutput {}

pub const DEFAULT_BANNER: &str =
    "/**\n * Generated by laravel-rust-typegen from `typegen:generate`.\n * Do not edit manually.\n */";

/// The generators to run and the options they share.
#[derive(Clone)]
pub struct Typegen {
    types: Types,
    generators: Vec<Arc<dyn Generator>>,
    import_extension: String,
    banner: String,
    format: Option<String>,
}

impl Default for Typegen {
    fn default() -> Self {
        Self {
            types: Types::new(),
            generators: vec![
                Arc::new(Routes::new()),
                Arc::new(Pages::new()),
                Arc::new(Enums::new()),
                Arc::new(Broadcast::new()),
            ],
            import_extension: String::new(),
            banner: DEFAULT_BANNER.to_owned(),
            format: None,
        }
    }
}

impl fmt::Debug for Typegen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Typegen")
            .field("types", &self.types)
            .field(
                "generators",
                &self
                    .generators
                    .iter()
                    .map(|generator| generator.name())
                    .collect::<Vec<_>>(),
            )
            .field("import_extension", &self.import_extension)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl Typegen {
    /// The types plus every built-in generator.
    pub fn new() -> Self {
        Self::default()
    }

    /// The types alone, for adding generators one by one.
    pub fn empty() -> Self {
        Self {
            generators: Vec::new(),
            ..Self::default()
        }
    }

    pub fn types(mut self, types: Types) -> Self {
        self.types = types;
        self
    }

    /// Adds `generator`, in place of the one with the same name, if any.
    pub fn with(mut self, generator: impl Generator) -> Self {
        let generator: Arc<dyn Generator> = Arc::new(generator);

        match self
            .generators
            .iter()
            .position(|existing| existing.name() == generator.name())
        {
            Some(index) => self.generators[index] = generator,
            None => self.generators.push(generator),
        }
        self
    }

    /// Removes the generator named `name`, such as [`Broadcast::NAME`].
    pub fn without(mut self, name: &str) -> Self {
        self.generators.retain(|generator| generator.name() != name);
        self
    }

    /// The extension relative imports end with: `""` for bundlers, `".js"` for `nodenext`, or
    /// `".ts"` for Node's type stripping.
    pub fn import_extension(mut self, extension: impl Into<String>) -> Self {
        self.import_extension = extension.into();
        self
    }

    /// The comment at the top of every file. `typegen:generate` only deletes stale files that
    /// start with it.
    pub fn banner(mut self, banner: impl Into<String>) -> Self {
        self.banner = banner.into();
        self
    }

    /// A shell command `typegen:generate` runs with the output folder appended, to format the
    /// files in your project's style, such as `npx prettier --write`.
    pub fn format_with(mut self, command: impl Into<String>) -> Self {
        self.format = Some(command.into());
        self
    }

    pub fn banner_text(&self) -> &str {
        &self.banner
    }

    pub fn format_command(&self) -> Option<&str> {
        self.format.as_deref()
    }

    /// Runs every generator over `manifest` and checks that each file parses.
    pub fn generate(&self, manifest: &Manifest) -> Result<Output, InvalidOutput> {
        let mut context = Context {
            manifest,
            types: &self.types,
            import_extension: &self.import_extension,
            files: Vec::new(),
            warnings: Vec::new(),
        };

        self.types.generate(&mut context);
        for generator in &self.generators {
            generator.generate(&mut context);
        }

        let mut errors = Vec::new();
        let files = context
            .files
            .into_iter()
            .map(|file| {
                let source = format!("{}\n\n{}\n", self.banner.trim_end(), file.source.trim());
                errors.extend(validate(&source).into_iter().map(|error| (file.path.clone(), error)));
                GeneratedFile {
                    path: file.path,
                    source,
                }
            })
            .collect();

        if errors.is_empty() {
            Ok(Output {
                files,
                warnings: context.warnings,
            })
        } else {
            Err(InvalidOutput { errors })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_builds_relative_specifiers() {
        assert_eq!(
            relative_specifier("routes/users/posts.ts", "runtime.ts", ""),
            "../../runtime"
        );
        assert_eq!(
            relative_specifier("routes/index.ts", "routes/users.ts", ".js"),
            "./users.js"
        );
        assert_eq!(relative_specifier("pages.ts", "types.ts", ""), "./types");
        assert_eq!(
            relative_specifier("app/routes/index.ts", "app/types.ts", ""),
            "../types"
        );
    }
}
