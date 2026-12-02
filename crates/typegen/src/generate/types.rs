use serde_json::Value;

use super::Context;
use crate::typescript::{Code, SchemaConverter, Type};

/// Writes a type for every schema in the manifest to one file, which the other generators import
/// from.
#[derive(Debug, Clone)]
pub struct Types {
    path: String,
    converter: SchemaConverter,
}

impl Default for Types {
    fn default() -> Self {
        Self {
            path: "types.ts".to_owned(),
            converter: SchemaConverter::new(),
        }
    }
}

impl Types {
    pub fn new() -> Self {
        Self::default()
    }

    /// The file, relative to the output folder. Defaults to `types.ts`.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    pub fn file(&self) -> &str {
        &self.path
    }

    /// Writes values with `format` as `ty`, such as `"date-time"` as `"string"`.
    pub fn format(mut self, format: impl Into<String>, ty: impl Into<String>) -> Self {
        self.converter = self.converter.format(format, ty);
        self
    }

    /// The TypeScript name of the schema `schema`.
    pub fn type_name(schema: &str) -> String {
        SchemaConverter::type_name(schema)
    }

    /// The type `schema` converts to.
    pub fn convert(&self, schema: &Value) -> Type {
        self.converter.convert(schema)
    }

    pub(super) fn generate(&self, context: &mut Context<'_>) {
        let schemas = &context.manifest().schemas;

        if schemas.is_empty() {
            return;
        }

        let mut code = Code::new();

        for (name, schema) in schemas {
            if let Some(description) = schema.get("description").and_then(Value::as_str) {
                code.doc(description);
            }
            code.line(format!(
                "export type {} = {}",
                Self::type_name(name),
                self.convert(schema).print()
            ));
            code.blank();
        }

        context.emit(self.path.clone(), code);
    }
}
