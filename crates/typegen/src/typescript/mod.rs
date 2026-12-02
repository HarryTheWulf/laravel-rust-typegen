//! Building blocks for writing TypeScript: an indenting [`Code`] writer, a [`Type`] tree that prints
//! itself with consistent layout, and [`validate`], which parses the result.

mod schema;

use std::fmt::Write as _;

pub use schema::SchemaConverter;

const INDENT: &str = "  ";

/// TypeScript source, written line by line at the current indentation.
///
/// Multi-line text passed to [`line`](Self::line), such as a printed [`Type`], is indented as a
/// whole, so nested output keeps its shape wherever it lands.
#[derive(Debug, Default, Clone)]
pub struct Code {
    source: String,
    depth: usize,
}

impl Code {
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes `text` at the current indentation, one line for each of its lines.
    pub fn line(&mut self, text: impl AsRef<str>) -> &mut Self {
        for line in text.as_ref().lines() {
            if line.is_empty() {
                self.source.push('\n');
            } else {
                let _ = writeln!(self.source, "{}{line}", INDENT.repeat(self.depth));
            }
        }
        self
    }

    /// Writes an empty line, unless the code is empty or already ends with one.
    pub fn blank(&mut self) -> &mut Self {
        if !self.source.is_empty() && !self.source.ends_with("\n\n") {
            self.source.push('\n');
        }
        self
    }

    /// Writes `open`, then `body` one level deeper, then `close`.
    pub fn block(&mut self, open: impl AsRef<str>, close: impl AsRef<str>, body: impl FnOnce(&mut Self)) -> &mut Self {
        self.line(open);
        self.depth += 1;
        body(self);
        self.depth -= 1;
        self.line(close)
    }

    /// Writes a JSDoc comment, on one line when `text` fits on one.
    pub fn doc(&mut self, text: &str) -> &mut Self {
        let text = text.trim().replace("*/", "*\\/");

        if text.is_empty() {
            return self;
        }

        if text.contains('\n') {
            self.line("/**");
            for line in text.lines() {
                self.line(if line.is_empty() {
                    " *".to_owned()
                } else {
                    format!(" * {line}")
                });
            }
            self.line(" */")
        } else {
            self.line(format!("/** {text} */"))
        }
    }

    /// Appends another piece of code at the current indentation.
    pub fn append(&mut self, code: &Code) -> &mut Self {
        self.line(&code.source)
    }

    pub fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    pub fn into_source(self) -> String {
        self.source
    }
}

/// A TypeScript type, printed with two-space indentation and one property per line.
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// A keyword or a reference to a named type, such as `string` or `User`.
    Named(String),
    /// A string literal type.
    String(String),
    /// Any other literal type, such as `42` or `true`, written as is.
    Literal(String),
    Array(Box<Type>),
    Tuple(Vec<Type>),
    Union(Vec<Type>),
    Intersection(Vec<Type>),
    Object(Vec<Property>),
    /// `Record<string, T>`.
    Record(Box<Type>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub name: String,
    pub optional: bool,
    pub ty: Type,
    pub description: Option<String>,
}

impl Type {
    pub fn named(name: impl Into<String>) -> Self {
        Self::Named(name.into())
    }

    pub fn unknown() -> Self {
        Self::named("unknown")
    }

    /// A union of `types`, flattened, without duplicates, and with `null` last.
    pub fn union(types: impl IntoIterator<Item = Type>) -> Self {
        let mut members: Vec<Type> = Vec::new();

        for ty in types {
            let flattened = match ty {
                Type::Union(inner) => inner,
                other => vec![other],
            };

            for member in flattened {
                if !members.contains(&member) {
                    members.push(member);
                }
            }
        }

        if members.iter().any(|member| *member == Type::named("unknown")) {
            return Type::unknown();
        }

        members.sort_by_key(|member| *member == Type::named("null"));

        match members.len() {
            0 => Type::named("never"),
            1 => members.remove(0),
            _ => Type::Union(members),
        }
    }

    pub fn intersection(types: impl IntoIterator<Item = Type>) -> Self {
        let mut members: Vec<Type> = types.into_iter().filter(|ty| *ty != Type::unknown()).collect();

        match members.len() {
            0 => Type::unknown(),
            1 => members.remove(0),
            _ => Type::Intersection(members),
        }
    }

    /// The type as TypeScript source, indented relative to its first line.
    pub fn print(&self) -> String {
        match self {
            Type::Named(name) | Type::Literal(name) => name.clone(),
            Type::String(value) => string(value),
            Type::Array(item) => match item.as_ref() {
                Type::Union(_) | Type::Intersection(_) => format!("Array<{}>", item.print()),
                _ => format!("{}[]", item.print()),
            },
            Type::Tuple(items) => format!("[{}]", items.iter().map(Type::print).collect::<Vec<_>>().join(", ")),
            Type::Union(members) => members.iter().map(Type::print).collect::<Vec<_>>().join(" | "),
            Type::Intersection(members) => members
                .iter()
                .map(|member| match member {
                    Type::Union(_) => format!("({})", member.print()),
                    _ => member.print(),
                })
                .collect::<Vec<_>>()
                .join(" & "),
            Type::Record(value) => format!("Record<string, {}>", value.print()),
            Type::Object(properties) if properties.is_empty() => "Record<string, never>".to_owned(),
            Type::Object(properties) => {
                let mut code = Code::new();
                code.block("{", "}", |code| {
                    for property in properties {
                        if let Some(description) = &property.description {
                            code.doc(description);
                        }
                        let optional = if property.optional { "?" } else { "" };
                        code.line(format!(
                            "{}{optional}: {}",
                            property_key(&property.name),
                            property.ty.print()
                        ));
                    }
                });
                code.into_source().trim_end().to_owned()
            }
        }
    }
}

const RESERVED: &[&str] = &[
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

/// `name` as an identifier: other characters become `_`, and a reserved word gets a trailing `_`,
/// so `delete` is `delete_`.
pub fn identifier(name: &str) -> String {
    let mut identifier: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '$' {
                character
            } else {
                '_'
            }
        })
        .collect();

    if identifier.is_empty() || identifier.starts_with(|character: char| character.is_ascii_digit()) {
        identifier.insert(0, '_');
    }

    if RESERVED.contains(&identifier.as_str()) {
        identifier.push('_');
    }

    identifier
}

pub fn is_identifier(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|character: char| character.is_ascii_digit())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '$')
}

/// An object key: bare when it is an identifier, quoted otherwise.
pub fn property_key(name: &str) -> String {
    if is_identifier(name) {
        name.to_owned()
    } else {
        string(name)
    }
}

/// A single-quoted string literal.
pub fn string(value: &str) -> String {
    let mut literal = String::with_capacity(value.len() + 2);
    literal.push('\'');

    for character in value.chars() {
        match character {
            '\'' => literal.push_str("\\'"),
            '\\' => literal.push_str("\\\\"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\u{2028}' => literal.push_str("\\u2028"),
            '\u{2029}' => literal.push_str("\\u2029"),
            other => literal.push(other),
        }
    }

    literal.push('\'');
    literal
}

/// The text of a template literal, with backticks, backslashes, and `${` escaped.
pub fn template_text(value: &str) -> String {
    value.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${")
}

/// A syntax error in generated TypeScript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Parses `source` as TypeScript and returns its syntax errors.
pub fn validate(source: &str) -> Vec<SyntaxError> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::ts()).parse();

    parsed
        .diagnostics
        .errors()
        .map(|error| {
            let offset = error.labels.first().map_or(0, |label| label.offset() as usize);
            let before = &source[..offset.min(source.len())];

            SyntaxError {
                line: before.matches('\n').count() + 1,
                column: before.len() - before.rfind('\n').map_or(0, |index| index + 1) + 1,
                message: error.message.to_string(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_indent_nested_lines() {
        let mut code = Code::new();
        code.block("export const a = {", "}", |code| {
            code.line("b: {\n  c: 1,\n},");
        });

        assert_eq!(code.into_source(), "export const a = {\n  b: {\n    c: 1,\n  },\n}\n");
    }

    #[test]
    fn objects_print_one_property_per_line() {
        let ty = Type::union([
            Type::Object(vec![Property {
                name: "user-id".into(),
                optional: true,
                ty: Type::Array(Box::new(Type::union([Type::named("string"), Type::named("null")]))),
                description: Some("The id.".into()),
            }]),
            Type::named("null"),
        ]);

        assert_eq!(
            ty.print(),
            "{\n  /** The id. */\n  'user-id'?: Array<string | null>\n} | null"
        );
    }

    #[test]
    fn unions_put_null_last_and_drop_duplicates() {
        let ty = Type::union([Type::named("null"), Type::named("string"), Type::named("string")]);
        assert_eq!(ty.print(), "string | null");
    }

    #[test]
    fn identifiers_avoid_reserved_words() {
        assert_eq!(identifier("delete"), "delete_");
        assert_eq!(identifier("order.shipped"), "order_shipped");
        assert_eq!(identifier("1st"), "_1st");
    }

    #[test]
    fn it_reports_syntax_errors_with_their_position() {
        assert!(validate("export const a = { b: 1 }\n").is_empty());

        let errors = validate("export const a = 1\nexport const = 2\n");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].line, 2);
    }
}
