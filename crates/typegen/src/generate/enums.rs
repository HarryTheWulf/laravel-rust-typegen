use serde_json::Value;

use super::{Context, Generator, Types};
use crate::typescript::{Code, property_key, string};

/// Writes a constant and a type for every schema that is a set of strings, as a unit enum
/// serializes, keyed by each value in PascalCase: `PostStatus.InReview` is `'in_review'`.
#[derive(Debug, Clone)]
pub struct Enums {
    path: String,
}

impl Default for Enums {
    fn default() -> Self {
        Self {
            path: "enums.ts".to_owned(),
        }
    }
}

impl Enums {
    pub const NAME: &str = "enums";

    pub fn new() -> Self {
        Self::default()
    }

    /// The file, relative to the output folder. Defaults to `enums.ts`.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }
}

impl Generator for Enums {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn generate(&self, context: &mut Context<'_>) {
        let mut code = Code::new();

        for (schema, values) in context
            .manifest()
            .schemas
            .iter()
            .filter_map(|(name, schema)| Some((name, string_values(schema)?)))
        {
            let name = Types::type_name(schema);
            let mut keys: Vec<String> = Vec::new();

            code.line(format!(
                "export type {name} = {}",
                values.iter().map(|value| string(value)).collect::<Vec<_>>().join(" | ")
            ));
            code.block(
                format!("export const {name} = {{"),
                format!("}} as const satisfies Record<string, {name}>"),
                |code| {
                    for value in &values {
                        let base = case_name(value);
                        let mut key = base.clone();
                        for suffix in 2.. {
                            if !keys.contains(&key) {
                                break;
                            }
                            key = format!("{base}{suffix}");
                        }
                        code.line(format!("{}: {},", property_key(&key), string(value)));
                        keys.push(key);
                    }
                },
            );
            code.blank();
        }

        if !code.is_empty() {
            context.emit(self.path.clone(), code);
        }
    }
}

/// The values of a schema that is nothing but a set of strings, as `enum` or as `oneOf` consts.
fn string_values(schema: &Value) -> Option<Vec<String>> {
    let values: Vec<&Value> = match (schema.get("enum"), schema.get("oneOf")) {
        (Some(Value::Array(values)), _) => values.iter().collect(),
        (_, Some(Value::Array(variants))) => variants
            .iter()
            .map(|variant| variant.get("const"))
            .collect::<Option<_>>()?,
        _ => return None,
    };

    let values: Vec<String> = values
        .into_iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    (!values.is_empty()).then_some(values)
}

/// A value's case name: `in_progress` and `in-progress` are `InProgress`.
fn case_name(value: &str) -> String {
    let name: String = value
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            characters
                .next()
                .map_or_else(String::new, |first| first.to_uppercase().chain(characters).collect())
        })
        .collect();

    if name.is_empty() || name.starts_with(|character: char| character.is_ascii_digit()) {
        format!("_{name}")
    } else {
        name
    }
}
