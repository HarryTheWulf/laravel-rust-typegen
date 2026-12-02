use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{Property, Type, identifier};

/// Converts the JSON Schema 2020-12 that schemars writes into TypeScript [`Type`]s.
///
/// A `$ref` to `#/$defs/{name}` becomes a reference to the type `name`. Formats map to `string` or
/// `number` by their schema type, unless [`format`](Self::format) names another type for them.
#[derive(Debug, Clone, Default)]
pub struct SchemaConverter {
    formats: BTreeMap<String, String>,
}

impl SchemaConverter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes values with `format` as `ty`, such as `"date-time"` as `"DateTime"`. The type must be
    /// in scope where it is used, as a global or a type you declare.
    pub fn format(mut self, format: impl Into<String>, ty: impl Into<String>) -> Self {
        self.formats.insert(format.into(), ty.into());
        self
    }

    /// The TypeScript name of the schema definition `name`.
    pub fn type_name(name: &str) -> String {
        identifier(name)
    }

    pub fn convert(&self, schema: &Value) -> Type {
        match schema {
            Value::Bool(true) => Type::unknown(),
            Value::Bool(false) => Type::named("never"),
            Value::Object(schema) => self.object_schema(schema),
            _ => Type::unknown(),
        }
    }

    fn object_schema(&self, schema: &Map<String, Value>) -> Type {
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let name = reference.rsplit('/').next().unwrap_or(reference);
            return Type::named(Self::type_name(name));
        }

        if let Some(value) = schema.get("const") {
            return literal(value);
        }

        if let Some(values) = schema.get("enum").and_then(Value::as_array) {
            return Type::union(values.iter().map(literal));
        }

        let mut parts = Vec::new();

        if let Some(base) = self.typed(schema) {
            parts.push(base);
        }

        for keyword in ["oneOf", "anyOf"] {
            if let Some(variants) = schema.get(keyword).and_then(Value::as_array) {
                parts.push(Type::union(variants.iter().map(|variant| self.convert(variant))));
            }
        }

        if let Some(members) = schema.get("allOf").and_then(Value::as_array) {
            parts.push(Type::intersection(members.iter().map(|member| self.convert(member))));
        }

        Type::intersection(parts)
    }

    /// The type the `type` keyword and its companions describe, if the schema has one.
    fn typed(&self, schema: &Map<String, Value>) -> Option<Type> {
        let types: Vec<&str> = match schema.get("type")? {
            Value::String(ty) => vec![ty.as_str()],
            Value::Array(types) => types.iter().filter_map(Value::as_str).collect(),
            _ => return None,
        };

        Some(Type::union(types.into_iter().map(|ty| self.single_type(ty, schema))))
    }

    fn single_type(&self, ty: &str, schema: &Map<String, Value>) -> Type {
        let format = schema.get("format").and_then(Value::as_str);

        if let Some(mapped) = format.and_then(|format| self.formats.get(format))
            && ty != "null"
        {
            return Type::named(mapped.clone());
        }

        match ty {
            "string" => Type::named("string"),
            "integer" | "number" => Type::named("number"),
            "boolean" => Type::named("boolean"),
            "null" => Type::named("null"),
            "array" => self.array(schema),
            "object" => self.object(schema),
            _ => Type::unknown(),
        }
    }

    fn array(&self, schema: &Map<String, Value>) -> Type {
        if let Some(items) = schema.get("prefixItems").and_then(Value::as_array) {
            return Type::Tuple(items.iter().map(|item| self.convert(item)).collect());
        }

        let item = schema
            .get("items")
            .map_or_else(Type::unknown, |items| self.convert(items));
        Type::Array(Box::new(item))
    }

    fn object(&self, schema: &Map<String, Value>) -> Type {
        let properties = schema.get("properties").and_then(Value::as_object);
        let additional = schema.get("additionalProperties");

        // A struct lists its properties, even when it has none, while a map only describes its values.
        let Some(properties) = properties.filter(|properties| !properties.is_empty()) else {
            return match additional {
                Some(Value::Bool(false)) => Type::Object(Vec::new()),
                Some(additional) => Type::Record(Box::new(self.convert(additional))),
                None if properties.is_some() => Type::Object(Vec::new()),
                None => Type::Record(Box::new(Type::unknown())),
            };
        };

        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|required| required.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();

        let object = Type::Object(
            properties
                .iter()
                .map(|(name, property)| Property {
                    name: name.clone(),
                    optional: !required.contains(&name.as_str()),
                    ty: self.convert(property),
                    description: property.get("description").and_then(Value::as_str).map(str::to_owned),
                })
                .collect(),
        );

        match additional {
            Some(Value::Bool(false)) | None => object,
            Some(additional) => Type::intersection([object, Type::Record(Box::new(self.convert(additional)))]),
        }
    }
}

fn literal(value: &Value) -> Type {
    match value {
        Value::String(value) => Type::String(value.clone()),
        Value::Null => Type::named("null"),
        other => Type::Literal(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn print(schema: Value) -> String {
        SchemaConverter::new().convert(&schema).print()
    }

    #[test]
    fn it_converts_objects_with_required_and_nullable_fields() {
        let schema = json!({
            "type": "object",
            "properties": {
                "id": { "type": "integer", "format": "uint64" },
                "name": { "type": ["string", "null"] },
                "tags": { "type": "array", "items": { "$ref": "#/$defs/Tag" } },
            },
            "required": ["id", "name"],
        });

        assert_eq!(
            print(schema),
            "{\n  id: number\n  name: string | null\n  tags?: Tag[]\n}"
        );
    }

    #[test]
    fn it_converts_serde_enums() {
        assert_eq!(
            print(json!({ "type": "string", "enum": ["draft", "published"] })),
            "'draft' | 'published'"
        );
        assert_eq!(
            print(
                json!({ "oneOf": [{ "const": "low" }, { "type": "object", "properties": { "High": { "type": "integer" } }, "required": ["High"] }] })
            ),
            "'low' | {\n  High: number\n}"
        );
        assert_eq!(
            print(json!({ "anyOf": [{ "$ref": "#/$defs/User" }, { "type": "null" }] })),
            "User | null"
        );
    }

    #[test]
    fn it_converts_maps_tuples_and_flattened_structs() {
        assert_eq!(
            print(json!({ "type": "object", "additionalProperties": { "type": "boolean" } })),
            "Record<string, boolean>"
        );
        assert_eq!(
            print(json!({ "type": "array", "prefixItems": [{ "type": "string" }, { "type": "number" }] })),
            "[string, number]"
        );
        assert_eq!(
            print(json!({ "allOf": [{ "$ref": "#/$defs/A" }, { "$ref": "#/$defs/B" }] })),
            "A & B"
        );
    }

    #[test]
    fn it_maps_formats_to_custom_types() {
        let converter = SchemaConverter::new().format("date-time", "DateTime");
        let ty = converter.convert(&json!({ "type": ["string", "null"], "format": "date-time" }));

        assert_eq!(ty.print(), "DateTime | null");
    }
}
