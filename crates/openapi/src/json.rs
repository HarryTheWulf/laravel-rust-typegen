use serde_json::{Value, json};

/// `schema`, also accepting `null`.
pub fn nullable(schema: Value) -> Value {
    let Value::Object(mut map) = schema else {
        return schema;
    };

    if map.is_empty() {
        return Value::Object(map);
    }

    if map.contains_key("$ref") {
        return json!({ "anyOf": [Value::Object(map), { "type": "null" }] });
    }

    for key in ["anyOf", "oneOf"] {
        if let Some(Value::Array(branches)) = map.get_mut(key) {
            if !branches.iter().any(is_null) {
                branches.push(json!({ "type": "null" }));
            }
            return Value::Object(map);
        }
    }

    match map.get_mut("type") {
        Some(Value::String(ty)) if ty == "null" => {}
        Some(Value::String(ty)) => {
            let ty = std::mem::take(ty);
            map.insert("type".into(), json!([ty, "null"]));
        }
        Some(Value::Array(types)) => {
            if !types.iter().any(|ty| ty == "null") {
                types.push(json!("null"));
            }
        }
        _ => return json!({ "anyOf": [Value::Object(map), { "type": "null" }] }),
    }

    if let Some(Value::Array(values)) = map.get_mut("enum")
        && !values.contains(&Value::Null)
    {
        values.push(Value::Null);
    }

    Value::Object(map)
}

/// `schema`, no longer accepting `null`.
pub fn non_null(schema: Value) -> Value {
    let Value::Object(mut map) = schema else {
        return schema;
    };

    for key in ["anyOf", "oneOf"] {
        if let Some(Value::Array(branches)) = map.get_mut(key) {
            branches.retain(|branch| !is_null(branch));
            if branches.len() == 1 && map.len() == 1 {
                return map
                    .remove(key)
                    .and_then(|mut branches| branches.as_array_mut()?.pop())
                    .unwrap_or_default();
            }
        }
    }

    if let Some(Value::Array(types)) = map.get_mut("type") {
        types.retain(|ty| ty != "null");
        if types.len() == 1 {
            let ty = types.pop().unwrap_or_default();
            map.insert("type".into(), ty);
        }
    }

    if let Some(Value::Array(values)) = map.get_mut("enum") {
        values.retain(|value| !value.is_null());
    }

    Value::Object(map)
}

pub fn is_null(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("null") && schema.as_object().is_some_and(|map| map.len() == 1)
}

/// The part of `schema` that isn't `null`, where constraints such as `maxLength` belong.
pub fn core_mut(schema: &mut Value) -> &mut Value {
    let single = ["anyOf", "oneOf"].into_iter().find(|key| {
        schema
            .get(*key)
            .and_then(Value::as_array)
            .is_some_and(|branches| branches.iter().filter(|branch| !is_null(branch)).count() == 1)
    });

    match single {
        Some(key) => schema[key]
            .as_array_mut()
            .and_then(|branches| branches.iter_mut().find(|branch| !is_null(branch)))
            .expect("one branch isn't null"),
        None => schema,
    }
}

/// The JSON type of `schema` other than `null`, such as `string`.
pub fn primary_type(schema: &Value) -> Option<&str> {
    match schema.get("type")? {
        Value::String(ty) => Some(ty),
        Value::Array(types) => types.iter().filter_map(Value::as_str).find(|ty| *ty != "null"),
        _ => None,
    }
}
