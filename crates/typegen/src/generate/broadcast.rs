use std::collections::BTreeMap;

use super::{Context, Generator};
use crate::Channel;
use crate::typescript::{Code, identifier, property_key, string, template_text};

/// Writes broadcast event payloads and channel names, and augments the global `Events` interface
/// `@laravel/echo-react` and `@laravel/echo-vue` read, so `useEcho` types each payload.
#[derive(Debug, Clone)]
pub struct Broadcast {
    path: String,
    augment_echo: bool,
}

impl Default for Broadcast {
    fn default() -> Self {
        Self {
            path: "broadcast.ts".to_owned(),
            augment_echo: true,
        }
    }
}

impl Broadcast {
    pub const NAME: &str = "broadcast";

    pub fn new() -> Self {
        Self::default()
    }

    /// The file, relative to the output folder. Defaults to `broadcast.ts`.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// Whether to augment Echo's global `Events` interface. Defaults to `true`.
    pub fn augment_echo(mut self, augment: bool) -> Self {
        self.augment_echo = augment;
        self
    }
}

impl Generator for Broadcast {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn generate(&self, context: &mut Context<'_>) {
        let manifest = context.manifest();

        if manifest.events.is_empty() && manifest.channels.is_empty() {
            return;
        }

        let mut imports = context.imports(&self.path);
        imports.declare([
            "BroadcastEvents",
            "BroadcastEvent",
            "BroadcastChannel",
            "events",
            "channels",
        ]);
        let mut code = Code::new();

        if !manifest.events.is_empty() {
            let payloads: Vec<(String, String)> = manifest
                .events
                .iter()
                .map(|(event, schema)| (listen_name(event), imports.schema(schema)))
                .collect();

            code.doc("Every broadcast event's payload, keyed by the name Echo listens for.");
            code.block("export type BroadcastEvents = {", "}", |code| {
                for (event, payload) in &payloads {
                    code.line(format!("{}: {payload}", property_key(event)));
                }
            });
            code.blank();
            code.line("export type BroadcastEvent = keyof BroadcastEvents");
            code.blank();
            code.doc("The name to listen for, as in `useEcho(channel, events.OrderShipped, ...)`.");
            code.block("export const events = {", "} as const", |code| {
                for event in manifest.events.keys() {
                    code.line(format!(
                        "{}: {},",
                        property_key(&identifier(event)),
                        string(&listen_name(event))
                    ));
                }
            });

            if self.augment_echo {
                code.blank();
                code.block("declare global {", "}", |code| {
                    code.line("interface Events extends BroadcastEvents {}");
                });
            }
        }

        if !manifest.channels.is_empty() {
            let mut tree = Node::default();
            for channel in &manifest.channels {
                if !tree.insert(&channel.pattern) {
                    context.warn(format!(
                        "Left out the channel `{}`: its segments clash with another channel's.",
                        channel.pattern
                    ));
                }
            }

            code.blank();
            code.doc("Every private and presence channel name, without its `private-` or `presence-` prefix.");
            code.block("export type BroadcastChannel =", "", |code| {
                for channel in &manifest.channels {
                    code.line(format!("| {}", channel_type(channel)));
                }
            });
            code.blank();
            code.doc("Channel names, as in `useEcho(channels.orders(order.id), ...)`.");
            code.line(format!("export const channels = {}", tree.render(&mut Vec::new())));
        }

        let mut file = Code::new();
        imports.write(&mut file);
        file.append(&code);
        context.emit(self.path.clone(), file);
    }
}

/// The name Echo listens for: a name with dots needs a leading dot, or Echo reads it as a namespace.
fn listen_name(event: &str) -> String {
    if event.contains('.') {
        format!(".{event}")
    } else {
        event.to_owned()
    }
}

/// A channel as a type, such as `` `orders.${string | number}` ``.
fn channel_type(channel: &Channel) -> String {
    if channel.parameters.is_empty() {
        return string(&channel.pattern);
    }

    let mut ty = String::from("`");
    for (index, segment) in channel.pattern.split('.').enumerate() {
        if index > 0 {
            ty.push('.');
        }
        if is_parameter(segment) {
            ty.push_str("${string | number}");
        } else {
            ty.push_str(&template_text(segment));
        }
    }
    ty.push('`');
    ty
}

fn is_parameter(segment: &str) -> bool {
    segment.starts_with('{') && segment.ends_with('}')
}

enum Segment {
    Literal(String),
    /// The index of the function parameter this segment takes.
    Parameter(usize),
}

/// Channels as a tree of their dotted segments, with a function at each parameter:
/// `users.{user}.notifications` is `channels.users(user).notifications`.
#[derive(Default)]
struct Node {
    leaf: Option<Vec<Segment>>,
    literals: BTreeMap<String, Node>,
    parameter: Option<(String, Box<Node>)>,
}

impl Node {
    /// Adds `pattern`, or returns `false` when it clashes with a channel already added, such as
    /// `orders` next to `orders.{order}`.
    fn insert(&mut self, pattern: &str) -> bool {
        if !self.fits(&pattern.split('.').collect::<Vec<_>>()) {
            return false;
        }

        let mut node = self;
        let mut segments = Vec::new();

        for segment in pattern.split('.') {
            if is_parameter(segment) {
                let name = segment.trim_matches(['{', '}']).to_owned();
                segments.push(Segment::Parameter(
                    segments.iter().filter(|s| matches!(s, Segment::Parameter(_))).count(),
                ));
                node = node.parameter.get_or_insert_with(|| (name, Box::default())).1.as_mut();
            } else {
                segments.push(Segment::Literal(segment.to_owned()));
                node = node.literals.entry(segment.to_owned()).or_default();
            }
        }

        node.leaf = Some(segments);
        true
    }

    fn fits(&self, segments: &[&str]) -> bool {
        let Some((segment, rest)) = segments.split_first() else {
            return self.leaf.is_none() && self.literals.is_empty() && self.parameter.is_none();
        };

        if self.leaf.is_some() {
            return false;
        }

        if is_parameter(segment) {
            let name = segment.trim_matches(['{', '}']);
            self.literals.is_empty()
                && self
                    .parameter
                    .as_ref()
                    .is_none_or(|(existing, node)| existing == name && node.fits(rest))
        } else {
            self.parameter.is_none() && self.literals.get(*segment).is_none_or(|node| node.fits(rest))
        }
    }

    fn render(&self, variables: &mut Vec<String>) -> String {
        if let Some(segments) = &self.leaf {
            let text: Vec<String> = segments
                .iter()
                .map(|segment| match segment {
                    Segment::Literal(text) => template_text(text),
                    Segment::Parameter(index) => format!("${{{}}}", variables[*index]),
                })
                .collect();
            return format!("`{}` as const", text.join("."));
        }

        if let Some((name, node)) = &self.parameter {
            let base = identifier(name);
            let mut variable = base.clone();
            for suffix in 2.. {
                if !variables.contains(&variable) {
                    break;
                }
                variable = format!("{base}{suffix}");
            }

            variables.push(variable.clone());
            let body = node.render(variables);
            variables.pop();

            let body = if body.starts_with('{') {
                format!("({body})")
            } else {
                body
            };
            return format!("({variable}: string | number) => {body}");
        }

        let mut code = Code::new();
        code.block("{", "}", |code| {
            for (key, node) in &self.literals {
                code.line(format!("{}: {},", property_key(key), node.render(variables)));
            }
        });
        code.into_source().trim_end().to_owned()
    }
}
