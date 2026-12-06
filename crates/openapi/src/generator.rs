use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::Schema;

pub(crate) const REF_PREFIX: &str = "#/components/schemas/";

/// Which side of the wire a schema describes.
///
/// Serde reads and writes a type differently: a `#[serde(default)]` field may be missing from a
/// request but is always in a response, and `skip_serializing` leaves a field out of responses
/// only. Named types whose two sides differ get two components, `User` and `UserInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mode {
    /// What the server reads: request bodies, query strings, and path parameters.
    Input,
    /// What the server writes: response bodies.
    Output,
}

impl Mode {
    /// Whether a field or variant that serde skips as given exists on this side.
    pub fn includes(self, skip_serializing: bool, skip_deserializing: bool) -> bool {
        match self {
            Self::Input => !skip_deserializing,
            Self::Output => !skip_serializing,
        }
    }

    /// The serialize name on the output side, the deserialize name on the input side.
    pub fn pick<'a>(self, serialize: &'a str, deserialize: &'a str) -> &'a str {
        match self {
            Self::Input => deserialize,
            Self::Output => serialize,
        }
    }

    fn marker(self) -> &'static str {
        match self {
            Self::Input => "@in",
            Self::Output => "@out",
        }
    }
}

/// Collects the schemas of named types as components while operations are described.
#[derive(Debug)]
pub struct Generator {
    mode: Mode,
    definitions: BTreeMap<(String, Mode), Value>,
    pending: HashSet<(String, Mode)>,
    owners: HashMap<String, &'static str>,
    names: HashMap<&'static str, String>,
    warnings: Vec<String>,
}

impl Default for Generator {
    fn default() -> Self {
        Self::new()
    }
}

impl Generator {
    pub fn new() -> Self {
        Self {
            mode: Mode::Output,
            definitions: BTreeMap::new(),
            pending: HashSet::new(),
            owners: HashMap::new(),
            names: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Runs `describe` with schemas generated for `mode`.
    pub fn with_mode<R>(&mut self, mode: Mode, describe: impl FnOnce(&mut Self) -> R) -> R {
        let previous = std::mem::replace(&mut self.mode, mode);
        let result = describe(self);
        self.mode = previous;
        result
    }

    /// The schema of `T` where another schema uses it: a `$ref` to its component when `T` is
    /// named, its definition otherwise.
    pub fn subschema<T: Schema + ?Sized>(&mut self) -> Value {
        let Some(name) = T::name() else {
            return T::schema(self);
        };

        let name = self.claim(name, std::any::type_name::<T>());
        let key = (name.clone(), self.mode);

        if !self.definitions.contains_key(&key) && !self.pending.contains(&key) {
            self.pending.insert(key.clone());
            let schema = T::schema(self);
            self.pending.remove(&key);
            self.definitions.insert(key, schema);
        }

        json!({ "$ref": format!("{REF_PREFIX}{name}{}", self.mode.marker()) })
    }

    /// The definition of `T` itself, even when it is named, such as to merge a flattened struct's
    /// properties into its parent.
    pub fn inline<T: Schema + ?Sized>(&mut self) -> Value {
        let schema = self.subschema::<T>();
        self.resolve(&schema).cloned().unwrap_or(schema)
    }

    /// The definition a `$ref` this generator made points to.
    pub fn resolve(&self, schema: &Value) -> Option<&Value> {
        let reference = schema.get("$ref")?.as_str()?.strip_prefix(REF_PREFIX)?;
        let (name, mode) = split_marker(reference)?;
        self.definitions.get(&(name.to_owned(), mode))
    }

    /// Records a problem the document can't express, reported when it is written.
    pub fn warn(&mut self, warning: impl Into<String>) {
        let warning = warning.into();
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    pub(crate) fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn claim(&mut self, name: String, type_name: &'static str) -> String {
        if let Some(claimed) = self.names.get(type_name) {
            return claimed.clone();
        }

        let mut candidate = name.clone();
        let mut suffix = 2;
        while self.owners.get(&candidate).is_some_and(|owner| *owner != type_name) {
            candidate = format!("{name}{suffix}");
            suffix += 1;
        }
        if candidate != name {
            self.warn(format!(
                "`{type_name}` is also named `{name}`, so its schema is `{candidate}`; name it with #[schema(rename = \"..\")]"
            ));
        }

        self.owners.insert(candidate.clone(), type_name);
        self.names.insert(type_name, candidate.clone());
        candidate
    }

    /// Decides each component's final name and rewrites every `$ref` in `document` to it.
    pub(crate) fn finish(&self, document: &mut Value) -> Map<String, Value> {
        let names: BTreeSet<&String> = self.definitions.keys().map(|(name, _)| name).collect();
        let mut differs: BTreeSet<String> = BTreeSet::new();

        for name in &names {
            let input = self.definitions.get(&((*name).clone(), Mode::Input));
            let output = self.definitions.get(&((*name).clone(), Mode::Output));
            if let (Some(input), Some(output)) = (input, output)
                && strip_markers(input) != strip_markers(output)
            {
                differs.insert((*name).clone());
            }
        }

        loop {
            let mut changed = false;
            for name in &names {
                if differs.contains(*name) {
                    continue;
                }
                let both = [Mode::Input, Mode::Output]
                    .iter()
                    .filter_map(|mode| self.definitions.get(&((*name).clone(), *mode)))
                    .count()
                    == 2;
                if !both {
                    continue;
                }
                let input = &self.definitions[&((*name).clone(), Mode::Input)];
                if references(input).iter().any(|reference| differs.contains(reference)) {
                    differs.insert((*name).clone());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        let mut finals: HashMap<(String, Mode), String> = HashMap::new();
        let mut taken: BTreeSet<String> = names.iter().map(|name| (*name).clone()).collect();
        for name in &names {
            for mode in [Mode::Input, Mode::Output] {
                if !self.definitions.contains_key(&((*name).clone(), mode)) {
                    continue;
                }
                let final_name = if mode == Mode::Input && differs.contains(*name) {
                    let mut candidate = format!("{name}Input");
                    let mut suffix = 2;
                    while taken.contains(&candidate) {
                        candidate = format!("{name}Input{suffix}");
                        suffix += 1;
                    }
                    taken.insert(candidate.clone());
                    candidate
                } else {
                    (*name).clone()
                };
                finals.insert(((*name).clone(), mode), final_name);
            }
        }

        let rewrite = |value: &mut Value| rewrite_refs(value, &finals);

        let mut components = BTreeMap::new();
        for ((name, mode), definition) in &self.definitions {
            let final_name = &finals[&(name.clone(), *mode)];
            if components.contains_key(final_name) {
                continue;
            }
            let mut definition = definition.clone();
            rewrite(&mut definition);
            components.insert(final_name.clone(), definition);
        }

        rewrite(document);
        components.into_iter().collect()
    }
}

fn split_marker(reference: &str) -> Option<(&str, Mode)> {
    if let Some(name) = reference.strip_suffix(Mode::Input.marker()) {
        Some((name, Mode::Input))
    } else {
        reference
            .strip_suffix(Mode::Output.marker())
            .map(|name| (name, Mode::Output))
    }
}

fn strip_markers(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    if key == "$ref"
                        && let Some(reference) = value.as_str()
                        && let Some((name, _)) = reference.strip_prefix(REF_PREFIX).and_then(split_marker)
                    {
                        return (key.clone(), Value::String(format!("{REF_PREFIX}{name}")));
                    }
                    (key.clone(), strip_markers(value))
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(strip_markers).collect()),
        other => other.clone(),
    }
}

fn references(value: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(map) => {
                if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                    && let Some((name, _)) = reference.strip_prefix(REF_PREFIX).and_then(split_marker)
                {
                    found.push(name.to_owned());
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
    found
}

fn rewrite_refs(value: &mut Value, finals: &HashMap<(String, Mode), String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get_mut("$ref")
                && let Some((name, mode)) = reference.strip_prefix(REF_PREFIX).and_then(split_marker)
                && let Some(final_name) = finals.get(&(name.to_owned(), mode))
            {
                *reference = format!("{REF_PREFIX}{final_name}");
            }
            for value in map.values_mut() {
                rewrite_refs(value, finals);
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_refs(item, finals);
            }
        }
        _ => {}
    }
}
