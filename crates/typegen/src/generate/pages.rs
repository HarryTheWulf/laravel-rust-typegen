use super::{Context, Generator};
use crate::typescript::{Code, property_key};

/// Writes the Inertia page map: `Pages`, `PageName`, `PageProps<T>`, and `SharedProps`, and types
/// `usePage().props` everywhere by augmenting Inertia's `InertiaConfig`.
#[derive(Debug, Clone)]
pub struct Pages {
    path: String,
    augment_inertia: bool,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            path: "pages.ts".to_owned(),
            augment_inertia: true,
        }
    }
}

impl Pages {
    pub const NAME: &str = "pages";

    pub fn new() -> Self {
        Self::default()
    }

    /// The file, relative to the output folder. Defaults to `pages.ts`.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// Whether to augment `@inertiajs/core`'s `InertiaConfig` with the shared props. Defaults to
    /// `true`.
    pub fn augment_inertia(mut self, augment: bool) -> Self {
        self.augment_inertia = augment;
        self
    }
}

impl Generator for Pages {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn generate(&self, context: &mut Context<'_>) {
        let manifest = context.manifest();

        if manifest.pages.is_empty() && manifest.shared.is_none() {
            return;
        }

        let mut imports = context.imports(&self.path);
        imports.declare(["Pages", "PageName", "PageProps", "SharedProps"]);

        let mut code = Code::new();
        code.doc("Every Inertia page component mapped to its props.");
        let pages: Vec<(String, String)> = manifest
            .pages
            .iter()
            .map(|(component, schema)| (property_key(component), imports.schema(schema)))
            .collect();
        if pages.is_empty() {
            code.line("export type Pages = Record<string, never>");
        } else {
            code.block("export type Pages = {", "}", |code| {
                for (component, ty) in &pages {
                    code.line(format!("{component}: {ty}"));
                }
            });
        }

        code.blank();
        code.line("export type PageName = keyof Pages");
        code.blank();
        code.doc("The props a page component receives, without the shared props.");
        code.line("export type PageProps<TPage extends PageName> = Pages[TPage]");
        code.blank();
        code.doc("The props every page shares.");
        let shared = manifest
            .shared
            .as_deref()
            .map_or_else(|| "Record<string, never>".to_owned(), |schema| imports.schema(schema));
        code.line(format!("export type SharedProps = {shared}"));

        if self.augment_inertia {
            code.blank();
            code.block("declare module '@inertiajs/core' {", "}", |code| {
                code.block("export interface InertiaConfig {", "}", |code| {
                    code.line("sharedPageProps: SharedProps");
                });
            });
        }

        let mut file = Code::new();
        imports.write(&mut file);
        file.append(&code);
        context.emit(self.path.clone(), file);
    }
}
