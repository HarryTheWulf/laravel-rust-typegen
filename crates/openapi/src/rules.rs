use serde_json::{Map, Value, json};

use crate::json::{core_mut, nullable, primary_type};

/// A `#[validate(..)]` rule as written, such as `max_length(255)`.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub name: &'static str,
    pub args: &'static [Arg],
}

/// An argument of a [`Rule`].
#[derive(Debug, Clone, Copy)]
pub enum Arg {
    Int(i128),
    Float(f64),
    Str(&'static str),
    Bool(bool),
    Ident(&'static str),
    List(&'static [Arg]),
    Rule(&'static Rule),
    Other,
}

impl Arg {
    fn number(&self) -> Option<Value> {
        match *self {
            Self::Int(value) => i64::try_from(value)
                .map(Value::from)
                .ok()
                .or_else(|| u64::try_from(value).ok().map(Value::from)),
            Self::Float(value) => serde_json::Number::from_f64(value).map(Value::Number),
            _ => None,
        }
    }

    fn value(&self) -> Option<Value> {
        match *self {
            Self::Str(value) => Some(Value::from(value)),
            Self::Bool(value) => Some(Value::from(value)),
            Self::Int(_) | Self::Float(_) => self.number(),
            _ => None,
        }
    }

    fn strings(&self) -> Vec<&'static str> {
        match *self {
            Self::Str(value) => vec![value],
            Self::List(items) => items.iter().flat_map(Self::strings).collect(),
            _ => Vec::new(),
        }
    }
}

impl Rule {
    fn number(&self, index: usize) -> Option<Value> {
        self.args.get(index).and_then(Arg::number)
    }

    fn values(&self) -> Vec<Value> {
        self.args
            .iter()
            .flat_map(|arg| match arg {
                Arg::List(items) => items.iter().filter_map(Arg::value).collect::<Vec<_>>(),
                other => other.value().into_iter().collect(),
            })
            .collect()
    }

    fn strings(&self) -> Vec<&'static str> {
        self.args.iter().flat_map(Arg::strings).collect()
    }

    fn has_ident(&self, ident: &str) -> bool {
        self.args
            .iter()
            .any(|arg| matches!(arg, Arg::Ident(name) if *name == ident))
    }

    pub(crate) fn is(&self, name: &str) -> bool {
        self.name == name
    }
}

/// Adds what `rules` say about a value to its schema: lengths, bounds, formats, patterns, and
/// allowed values. Rules that compare fields or query the database have no JSON Schema form.
pub fn apply(schema: &mut Value, rules: &[Rule]) {
    if rules.iter().any(|rule| rule.is("nullable")) {
        *schema = nullable(std::mem::take(schema));
    }

    let core = core_mut(schema);
    if core.get("$ref").is_some() || !core.is_object() {
        return;
    }

    for rule in rules {
        apply_rule(core, rule);
    }
}

fn apply_rule(schema: &mut Value, rule: &Rule) {
    let kind = Kind::of(schema);
    let map = schema.as_object_mut().expect("an object schema");

    match rule.name {
        "min_length" => set(map, "minLength", rule.number(0)),
        "max_length" => set(map, "maxLength", rule.number(0)),
        "min_value" => set(map, "minimum", rule.number(0)),
        "max_value" => set(map, "maximum", rule.number(0)),
        "gt" => set(map, "exclusiveMinimum", rule.number(0)),
        "gte" => set(map, "minimum", rule.number(0)),
        "lt" => set(map, "exclusiveMaximum", rule.number(0)),
        "lte" => set(map, "maximum", rule.number(0)),
        "min_items" => set(map, "minItems", rule.number(0)),
        "max_items" => set(map, "maxItems", rule.number(0)),
        "multiple_of" => set(map, "multipleOf", rule.number(0)),
        "min" | "max" | "between" => {
            let (low, high) = match rule.name {
                "min" => (rule.number(0), None),
                "max" => (None, rule.number(0)),
                _ => (rule.number(0), rule.number(1)),
            };
            let (low_key, high_key) = match kind {
                Kind::String => ("minLength", "maxLength"),
                Kind::Array => ("minItems", "maxItems"),
                Kind::Number => ("minimum", "maximum"),
                Kind::Object => ("minProperties", "maxProperties"),
                Kind::File => ("x-minKilobytes", "x-maxKilobytes"),
                Kind::Other => return,
            };
            set(map, low_key, low);
            set(map, high_key, high);
        }
        "min_kilobytes" => set(map, "x-minKilobytes", rule.number(0)),
        "max_kilobytes" => set(map, "x-maxKilobytes", rule.number(0)),
        "filled" => match kind {
            Kind::String => set_default(map, "minLength", json!(1)),
            Kind::Array => set_default(map, "minItems", json!(1)),
            _ => {}
        },
        "digits" | "digits_between" | "min_digits" | "max_digits" => digits(map, kind, rule),
        "email" | "email_address" => set_default(map, "format", json!("email")),
        "url" => set_default(map, "format", json!("uri")),
        "uuid" => set_default(map, "format", json!("uuid")),
        "ipv4" => set_default(map, "format", json!("ipv4")),
        "ipv6" => set_default(map, "format", json!("ipv6")),
        "rfc3339" => set_default(map, "format", json!("date-time")),
        "password" | "current_password" => set_default(map, "format", json!("password")),
        "ulid" => set_default(map, "pattern", json!("^[0-7][0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{25}$")),
        "hex_color" => set_default(
            map,
            "pattern",
            json!("^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"),
        ),
        "mac_address" => set_default(
            map,
            "pattern",
            json!("^(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}$|^(?:[0-9A-Fa-f]{4}\\.){2}[0-9A-Fa-f]{4}$"),
        ),
        "ascii" => set_default(map, "pattern", json!("^[\\x00-\\x7F]*$")),
        "alpha" if rule.has_ident("ascii") => set_default(map, "pattern", json!("^[a-zA-Z]+$")),
        "alpha_num" if rule.has_ident("ascii") => set_default(map, "pattern", json!("^[a-zA-Z0-9]+$")),
        "alpha_dash" if rule.has_ident("ascii") => set_default(map, "pattern", json!("^[a-zA-Z0-9_-]+$")),
        "regex" => {
            if let Some(Arg::Str(pattern)) = rule.args.first() {
                set_default(map, "pattern", json!(pattern));
            }
        }
        "starts_with" => {
            let prefixes: Vec<String> = rule.strings().iter().map(|prefix| escape(prefix)).collect();
            if !prefixes.is_empty() {
                set_default(map, "pattern", json!(format!("^(?:{})", prefixes.join("|"))));
            }
        }
        "ends_with" => {
            let suffixes: Vec<String> = rule.strings().iter().map(|suffix| escape(suffix)).collect();
            if !suffixes.is_empty() {
                set_default(map, "pattern", json!(format!("(?:{})$", suffixes.join("|"))));
            }
        }
        "one_of" | "in" => {
            let values = rule.values();
            if !values.is_empty() {
                let nullable =
                    matches!(map.get("type"), Some(Value::Array(types)) if types.iter().any(|ty| ty == "null"));
                let mut values = values;
                if nullable {
                    values.push(Value::Null);
                }
                map.insert("enum".into(), Value::Array(values));
            }
        }
        "not_one_of" | "not_in" => {
            let values = rule.values();
            if !values.is_empty() {
                map.insert("not".into(), json!({ "enum": values }));
            }
        }
        "distinct" => set_default(map, "uniqueItems", json!(true)),
        "mimes" | "mimetypes" => {
            let types = rule.strings();
            if !types.is_empty() {
                map.insert("contentMediaType".into(), json!(types.join(", ")));
            }
        }
        "image" => set_default(map, "contentMediaType", json!("image/*")),
        "extensions" => {
            let extensions = rule.strings();
            if !extensions.is_empty() {
                map.insert("x-extensions".into(), json!(extensions));
            }
        }
        "timezone" => set_default(map, "x-format", json!("timezone")),
        "json" => set_default(map, "contentMediaType", json!("application/json")),
        "each" => {
            let rules: Vec<Rule> = rule
                .args
                .iter()
                .filter_map(|arg| match arg {
                    Arg::Rule(rule) => Some(**rule),
                    _ => None,
                })
                .collect();
            for key in ["items", "additionalProperties"] {
                if let Some(items) = map.get_mut(key).filter(|items| items.is_object()) {
                    apply(items, &rules);
                }
            }
        }
        _ => {}
    }
}

fn digits(map: &mut Map<String, Value>, kind: Kind, rule: &Rule) {
    let (min, max) = match rule.name {
        "digits" => (rule.number(0), rule.number(0)),
        "digits_between" => (rule.number(0), rule.number(1)),
        "min_digits" => (rule.number(0), None),
        _ => (None, rule.number(0)),
    };
    let count = |value: Option<Value>| value.and_then(|value| value.as_u64());

    match kind {
        Kind::String => {
            let min = count(min).unwrap_or(1);
            let pattern = match count(max) {
                Some(max) if max == min => format!("^[0-9]{{{min}}}$"),
                Some(max) => format!("^[0-9]{{{min},{max}}}$"),
                None => format!("^[0-9]{{{min},}}$"),
            };
            set_default(map, "pattern", json!(pattern));
        }
        Kind::Number => {
            if let Some(min) = count(min).filter(|min| (1..19).contains(min)) {
                set_default(map, "minimum", json!(10_i64.pow(min as u32 - 1)));
            }
            if let Some(max) = count(max).filter(|max| (1..19).contains(max)) {
                set_default(map, "maximum", json!(10_i64.pow(max as u32) - 1));
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    String,
    File,
    Number,
    Array,
    Object,
    Other,
}

impl Kind {
    fn of(schema: &Value) -> Self {
        match primary_type(schema) {
            Some("string") if schema.get("format").and_then(Value::as_str) == Some("binary") => Self::File,
            Some("string") => Self::String,
            Some("integer" | "number") => Self::Number,
            Some("array") => Self::Array,
            Some("object") => Self::Object,
            _ => Self::Other,
        }
    }
}

fn set(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        map.insert(key.into(), value);
    }
}

fn set_default(map: &mut Map<String, Value>, key: &str, value: Value) {
    map.entry(key).or_insert(value);
}

fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        if "\\^$.|?*+()[]{}/".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_applies_lengths_to_strings_and_bounds_to_numbers() {
        let mut text = json!({ "type": ["string", "null"] });
        apply(
            &mut text,
            &[Rule {
                name: "max",
                args: &[Arg::Int(255)],
            }],
        );
        assert_eq!(text, json!({ "type": ["string", "null"], "maxLength": 255 }));

        let mut number = json!({ "type": "integer" });
        apply(
            &mut number,
            &[Rule {
                name: "between",
                args: &[Arg::Int(1), Arg::Int(10)],
            }],
        );
        assert_eq!(number, json!({ "type": "integer", "minimum": 1, "maximum": 10 }));
    }

    #[test]
    fn it_applies_each_to_items() {
        static INNER: Rule = Rule {
            name: "max_length",
            args: &[Arg::Int(3)],
        };
        static EACH: [Arg; 1] = [Arg::Rule(&INNER)];
        let mut list = json!({ "type": "array", "items": { "type": "string" } });
        apply(
            &mut list,
            &[Rule {
                name: "each",
                args: &EACH,
            }],
        );
        assert_eq!(list["items"], json!({ "type": "string", "maxLength": 3 }));
    }

    #[test]
    fn it_keeps_null_in_an_enum_of_a_nullable_field() {
        let mut choice = json!({ "type": ["string", "null"] });
        apply(
            &mut choice,
            &[Rule {
                name: "one_of",
                args: &[Arg::List(&[Arg::Str("a"), Arg::Str("b")])],
            }],
        );
        assert_eq!(choice["enum"], json!(["a", "b", null]));
    }
}
