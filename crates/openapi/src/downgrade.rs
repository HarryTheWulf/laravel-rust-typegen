use serde_json::{Map, Value, json};

use crate::json::is_null;

/// Rewrites an OpenAPI 3.1 document as 3.0: `nullable` instead of `null` types, `items` instead
/// of `prefixItems`, and `enum` instead of `const`.
pub fn to_3_0(document: &mut Value) {
    document["openapi"] = json!("3.0.3");

    if let Some(Value::Object(paths)) = document.get_mut("paths") {
        for item in paths.values_mut() {
            let Some(item) = item.as_object_mut() else { continue };
            for operation in item.values_mut() {
                operation_schemas(operation);
            }
        }
    }

    if let Some(Value::Object(schemas)) = document.pointer_mut("/components/schemas") {
        for schema in schemas.values_mut() {
            downgrade(schema);
        }
    }
}

fn operation_schemas(operation: &mut Value) {
    if let Some(Value::Array(parameters)) = operation.get_mut("parameters") {
        for parameter in parameters {
            if let Some(schema) = parameter.get_mut("schema") {
                downgrade(schema);
            }
        }
    }

    for pointer in ["/requestBody/content", "/responses"] {
        let Some(found) = operation.pointer_mut(pointer) else {
            continue;
        };
        let mut stack = vec![found];
        while let Some(value) = stack.pop() {
            let Value::Object(map) = value else { continue };
            for (key, value) in map.iter_mut() {
                if key == "schema" {
                    downgrade(value);
                } else {
                    stack.push(value);
                }
            }
        }
    }

    if let Some(Value::Object(content)) = operation.pointer_mut("/requestBody/content")
        && let Some(Value::Object(multipart)) = content.get_mut("multipart/form-data")
    {
        let encoding = multipart
            .get_mut("schema")
            .and_then(|schema| schema.get_mut("properties"))
            .and_then(Value::as_object_mut)
            .map(|properties| {
                properties
                    .iter_mut()
                    .filter_map(|(name, property)| {
                        let media = property.as_object_mut()?.remove("contentMediaType")?;
                        Some((name.clone(), json!({ "contentType": media })))
                    })
                    .collect::<Map<String, Value>>()
            })
            .unwrap_or_default();
        if !encoding.is_empty() {
            multipart.insert("encoding".into(), Value::Object(encoding));
        }
    }
}

fn downgrade(schema: &mut Value) {
    let Value::Object(map) = schema else { return };

    let mut nullable = false;
    for key in ["anyOf", "oneOf"] {
        if let Some(Value::Array(branches)) = map.get_mut(key)
            && branches.iter().any(is_null)
        {
            branches.retain(|branch| !is_null(branch));
            nullable = true;
        }
    }

    for key in ["properties", "patternProperties", "$defs"] {
        if let Some(Value::Object(children)) = map.get_mut(key) {
            for child in children.values_mut() {
                downgrade(child);
            }
        }
    }
    for key in ["items", "additionalProperties", "not", "contains"] {
        if let Some(child) = map.get_mut(key).filter(|child| child.is_object()) {
            downgrade(child);
        }
    }
    for key in ["anyOf", "oneOf", "allOf", "prefixItems"] {
        if let Some(Value::Array(children)) = map.get_mut(key) {
            for child in children {
                downgrade(child);
            }
        }
    }

    if let Some(Value::Array(items)) = map.remove("prefixItems") {
        let items: Vec<Value> = items
            .into_iter()
            .filter(|item| !item.as_object().is_some_and(Map::is_empty))
            .collect();
        map.insert(
            "items".into(),
            match items.len() {
                0 => json!({}),
                1 => items.into_iter().next().unwrap_or_default(),
                _ => json!({ "anyOf": items }),
            },
        );
    }

    if let Some(value) = map.remove("const") {
        map.insert("enum".into(), json!([value]));
    }

    if let Some(Value::Array(examples)) = map.remove("examples")
        && let Some(example) = examples.into_iter().next()
    {
        map.insert("example".into(), example);
    }

    for (exclusive, inclusive) in [("exclusiveMinimum", "minimum"), ("exclusiveMaximum", "maximum")] {
        if let Some(bound) = map.get(exclusive).filter(|bound| bound.is_number()).cloned() {
            map.insert(inclusive.into(), bound);
            map.insert(exclusive.into(), json!(true));
        }
    }

    if let Some(Value::Array(types)) = map.get("type").cloned() {
        let others: Vec<Value> = types.iter().filter(|ty| *ty != "null").cloned().collect();
        nullable |= others.len() < types.len();
        match others.len() {
            0 => {
                map.remove("type");
            }
            1 => {
                map.insert("type".into(), others[0].clone());
            }
            _ => {
                map.remove("type");
                map.insert(
                    "anyOf".into(),
                    Value::Array(others.into_iter().map(|ty| json!({ "type": ty })).collect()),
                );
            }
        }
    } else if map.get("type") == Some(&json!("null")) {
        map.remove("type");
        nullable = true;
    }

    for key in ["anyOf", "oneOf"] {
        let Some(Value::Array(branches)) = map.get_mut(key) else {
            continue;
        };
        if branches.len() == 1 {
            let branch = branches.pop().unwrap_or_default();
            map.remove(key);
            if branch.get("$ref").is_some() {
                map.insert("allOf".into(), json!([branch]));
            } else if let Value::Object(branch) = branch {
                for (key, value) in branch {
                    map.entry(key).or_insert(value);
                }
            }
        }
    }

    if let Some(Value::Array(values)) = map.get_mut("enum")
        && values.contains(&Value::Null)
    {
        values.retain(|value| !value.is_null());
        nullable = true;
    }

    if map.contains_key("$ref") && map.len() > 1 {
        let reference = map.remove("$ref").unwrap_or_default();
        map.insert("allOf".into(), json!([{ "$ref": reference }]));
    }

    if nullable {
        map.insert("nullable".into(), json!(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rewrites_null_types_as_nullable() {
        let mut schema = json!({ "type": ["string", "null"], "maxLength": 3 });
        downgrade(&mut schema);
        assert_eq!(schema, json!({ "type": "string", "maxLength": 3, "nullable": true }));

        let mut reference = json!({ "anyOf": [{ "$ref": "#/components/schemas/User" }, { "type": "null" }] });
        downgrade(&mut reference);
        assert_eq!(
            reference,
            json!({ "allOf": [{ "$ref": "#/components/schemas/User" }], "nullable": true })
        );
    }
}
