use serde_json::{Map, Value, json};

use crate::Generator;
use crate::generator::Mode;
use crate::json::{non_null, nullable};
use crate::rules::{self, Rule};

/// Description, example, and other keywords the derive adds to a schema.
#[derive(Debug, Clone)]
pub struct Annotations {
    pub description: Option<&'static str>,
    pub deprecated: bool,
    pub example: Option<Value>,
    pub format: Option<&'static str>,
    pub nullable: bool,
}

/// `schema` with the keywords of `annotations`.
pub fn annotate(schema: Value, annotations: &Annotations) -> Value {
    let mut schema = if annotations.nullable { nullable(schema) } else { schema };
    let Some(map) = schema.as_object_mut() else {
        return schema;
    };

    if let Some(description) = annotations.description {
        map.entry("description").or_insert_with(|| json!(description));
    }
    if annotations.deprecated {
        map.insert("deprecated".into(), json!(true));
    }
    if let Some(example) = &annotations.example {
        map.insert("examples".into(), json!([example]));
    }
    if let Some(format) = annotations.format {
        map.insert("format".into(), json!(format));
    }
    schema
}

/// One named field of a struct, as the derive describes it.
pub struct FieldSpec<'a> {
    pub key: &'a str,
    pub schema: Value,
    /// Whether the field's type may be missing on this side, as an `Option` may in a request.
    pub optional: bool,
    /// Whether serde fills the field in when a request leaves it out.
    pub default: bool,
    /// Whether serde leaves the field out of some responses, with `skip_serializing_if`.
    pub skip_if: bool,
    pub rules: &'a [Rule],
    pub annotations: Annotations,
}

/// The properties of an object schema, built a field at a time.
#[derive(Debug, Default)]
pub struct Object {
    properties: Map<String, Value>,
    required: Vec<String>,
    all_of: Vec<Value>,
}

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn field(&mut self, generator: &Generator, field: FieldSpec<'_>) {
        let mode = generator.mode();
        let mut schema = field.schema;
        let rule = |name: &str| field.rules.iter().any(|rule| rule.is(name));

        let required = match mode {
            Mode::Output => !field.optional && !field.skip_if,
            Mode::Input if rule("sometimes") => false,
            Mode::Input => {
                rule("required") || rule("present") || rule("accepted") || !(field.optional || field.default)
            }
        };

        if mode == Mode::Input {
            if rule("required") {
                schema = non_null(schema);
            }
            rules::apply(&mut schema, field.rules);
        }

        let schema = annotate(schema, &field.annotations);

        if mode == Mode::Input && rule("confirmed") {
            self.property(&format!("{}_confirmation", field.key), schema.clone(), required);
        }
        self.property(field.key, schema, required);
    }

    /// Adds a property, as the `Schema` of a flattened field does.
    pub fn property(&mut self, key: &str, schema: Value, required: bool) {
        self.properties.insert(key.to_owned(), schema);
        self.required.retain(|existing| existing != key);
        if required {
            self.required.push(key.to_owned());
        }
    }

    /// Merges a flattened struct's properties, or requires its schema too when it isn't a plain
    /// object, such as a flattened enum.
    pub fn flatten(&mut self, schema: Value) {
        let plain = schema.get("type").and_then(Value::as_str) == Some("object")
            && schema.get("properties").is_some()
            && schema.get("oneOf").is_none()
            && schema.get("anyOf").is_none();

        if !plain {
            self.all_of.push(schema);
            return;
        }

        let required: Vec<String> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|keys| keys.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();

        if let Some(Value::Object(properties)) = schema.get("properties") {
            for (key, property) in properties {
                self.property(key, property.clone(), required.contains(key));
            }
        }
    }

    pub fn finish(self, generator: &Generator, deny_unknown_fields: bool) -> Value {
        let mut map = Map::new();
        map.insert("type".into(), json!("object"));
        map.insert("properties".into(), Value::Object(self.properties));
        if !self.required.is_empty() {
            map.insert("required".into(), json!(self.required));
        }
        if deny_unknown_fields && generator.mode() == Mode::Input {
            map.insert("additionalProperties".into(), json!(false));
        }

        if self.all_of.is_empty() {
            return Value::Object(map);
        }

        let mut all_of = vec![Value::Object(map)];
        all_of.extend(self.all_of);
        json!({ "allOf": all_of })
    }
}

/// Accepts any value, for fields serialized by a function the derive can't read.
pub fn any() -> Value {
    json!({})
}

pub fn null() -> Value {
    json!({ "type": "null" })
}

/// A fixed-length array, as serde writes a tuple.
pub fn tuple(items: Vec<Value>) -> Value {
    let length = items.len();
    json!({ "type": "array", "prefixItems": items, "minItems": length, "maxItems": length })
}

pub fn string_enum(values: &[&str]) -> Value {
    json!({ "type": "string", "enum": values })
}

/// How serde tags an enum's variants.
#[derive(Debug, Clone, Copy)]
pub enum Tagging {
    External,
    Internal(&'static str),
    Adjacent(&'static str, &'static str),
    Untagged,
}

/// The schema of one variant of a data-carrying enum.
pub fn variant(tagging: Tagging, name: &str, payload: Option<Value>) -> Value {
    let tag = json!({ "type": "string", "enum": [name] });

    match (tagging, payload) {
        (Tagging::External, None) => tag,
        (Tagging::External, Some(payload)) => json!({
            "type": "object",
            "properties": { name: payload },
            "required": [name],
            "additionalProperties": false,
        }),
        (Tagging::Internal(key), None) | (Tagging::Adjacent(key, _), None) => json!({
            "type": "object",
            "properties": { key: tag },
            "required": [key],
        }),
        (Tagging::Internal(key), Some(mut payload)) => {
            let merged = payload.get("type").and_then(Value::as_str) == Some("object")
                && payload.get("properties").is_some_and(Value::is_object);
            if merged {
                payload["properties"]
                    .as_object_mut()
                    .expect("an object")
                    .shift_insert(0, key.to_owned(), tag);
                let required = payload
                    .as_object_mut()
                    .expect("an object")
                    .entry("required")
                    .or_insert_with(|| json!([]));
                if let Some(required) = required.as_array_mut() {
                    required.insert(0, json!(key));
                }
                payload
            } else {
                json!({
                    "allOf": [
                        { "type": "object", "properties": { key: tag }, "required": [key] },
                        payload,
                    ],
                })
            }
        }
        (Tagging::Adjacent(key, content), Some(payload)) => json!({
            "type": "object",
            "properties": { key: tag, content: payload },
            "required": [key, content],
        }),
        (Tagging::Untagged, None) => null(),
        (Tagging::Untagged, Some(payload)) => payload,
    }
}

pub fn one_of(variants: Vec<Value>) -> Value {
    let strings: Option<Vec<Value>> = variants
        .iter()
        .map(|variant| {
            let map = variant.as_object()?;
            let only_enum = map
                .keys()
                .all(|key| key == "type" || key == "enum" || key == "description");
            let values = map.get("enum")?.as_array()?;
            (only_enum && map.get("type")? == "string" && values.len() == 1).then(|| values[0].clone())
        })
        .collect();

    match strings {
        Some(values) if !values.is_empty() => json!({ "type": "string", "enum": values }),
        _ => json!({ "oneOf": variants }),
    }
}
