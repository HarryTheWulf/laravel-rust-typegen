use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use super::{Context, Generator};
use crate::typescript::{Code, identifier, string};
use crate::{Parameter, Route};

/// Splits a route into its module path and handler name, such as `["users", "posts", "index"]`.
pub type RouteNamer = Arc<dyn Fn(&Route) -> Vec<String> + Send + Sync>;

/// Writes a module of route functions for each handler module, plus the helpers they share.
///
/// Every function returns `{ url, method }`, which Inertia's `<Link>`, `<Form>`, and `router`
/// accept, and has `.url()`, `.definition`, and one variant per method.
#[derive(Clone)]
pub struct Routes {
    path: String,
    runtime: String,
    namer: RouteNamer,
}

impl fmt::Debug for Routes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Routes")
            .field("path", &self.path)
            .field("runtime", &self.runtime)
            .finish_non_exhaustive()
    }
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            path: "routes".to_owned(),
            runtime: "runtime.ts".to_owned(),
            namer: Arc::new(|route| route.name.split('.').map(str::to_owned).collect()),
        }
    }
}

const RUNTIME: &str = include_str!("runtime.ts");

impl Routes {
    pub const NAME: &str = "routes";

    pub fn new() -> Self {
        Self::default()
    }

    /// The folder for route modules, relative to the output folder. Defaults to `routes`.
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// The file for the helpers route modules import. Defaults to `runtime.ts`.
    pub fn runtime(mut self, path: impl Into<String>) -> Self {
        self.runtime = path.into();
        self
    }

    /// Names each route function: the module path, then the handler. Defaults to splitting the
    /// route's name on dots.
    pub fn namer(mut self, namer: impl Fn(&Route) -> Vec<String> + Send + Sync + 'static) -> Self {
        self.namer = Arc::new(namer);
        self
    }

    /// Routes grouped by module path, such as `users/posts`, each with its handler name. Routes
    /// with a single segment go to `root`, and a second route on a handler is left out.
    fn modules<'a>(&self, routes: &'a [Route]) -> BTreeMap<String, Vec<(String, &'a Route)>> {
        let mut modules: BTreeMap<String, Vec<(String, &Route)>> = BTreeMap::new();

        for route in routes {
            let segments: Vec<String> = (self.namer)(route)
                .into_iter()
                .filter(|segment| !segment.is_empty())
                .collect();
            let handler = segments.last().cloned().unwrap_or_else(|| "route".to_owned());
            let module = if segments.len() > 1 {
                segments[..segments.len() - 1].join("/")
            } else {
                "root".to_owned()
            };
            let handlers = modules.entry(module).or_default();

            if !handlers.iter().any(|(existing, _)| *existing == handler) {
                handlers.push((handler, route));
            }
        }

        modules
    }
}

impl Generator for Routes {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn generate(&self, context: &mut Context<'_>) {
        let modules = self.modules(&context.manifest().routes);

        if modules.is_empty() {
            return;
        }

        let mut runtime = Code::new();
        runtime.line(RUNTIME);
        context.emit(self.runtime.clone(), runtime);

        // Every folder lists its child modules, so `routes/index.ts` reaches all of them.
        let mut children: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for module in modules.keys() {
            let segments: Vec<&str> = module.split('/').collect();
            for depth in 0..segments.len() {
                children
                    .entry(segments[..depth].join("/"))
                    .or_default()
                    .insert(segments[depth].to_owned());
            }
        }

        let file_of = |module: &str| format!("{}/{module}.ts", self.path);
        let paths: BTreeSet<String> = modules
            .keys()
            .cloned()
            .chain(children.keys().filter(|module| !module.is_empty()).cloned())
            .collect();

        for module in paths {
            let file = file_of(&module);
            let mut imports = context.imports(&file);
            let mut code = Code::new();
            let routes = modules.get(&module).map(Vec::as_slice).unwrap_or_default();

            if !routes.is_empty() {
                imports.value(&self.runtime, "buildUrl");
                imports.type_only(&self.runtime, "RouteDefinition");
                imports.type_only(&self.runtime, "RouteOptions");
                if routes
                    .iter()
                    .flat_map(|(_, route)| &route.parameters)
                    .any(|parameter| !parameter.wildcard)
                {
                    imports.type_only(&self.runtime, "RouteParameter");
                }
            }

            for child in children.get(&module).into_iter().flatten() {
                code.line(format!(
                    "export * as {} from '{}'",
                    identifier(child),
                    imports.specifier(&file_of(&format!("{module}/{child}")))
                ));
            }

            for (handler, route) in routes {
                code.blank();
                route_function(&mut code, handler, route);
            }

            let mut file_code = Code::new();
            imports.write(&mut file_code);
            file_code.append(&code);
            context.emit(file, file_code);
        }

        let index = format!("{}/index.ts", self.path);
        let imports = context.imports(&index);
        let mut code = Code::new();
        for child in children.get("").into_iter().flatten() {
            code.line(format!(
                "export * as {} from '{}'",
                identifier(child),
                imports.specifier(&file_of(child))
            ));
        }
        context.emit(index, code);
    }
}

/// The method a client sends: `GET` over its implicit `HEAD`, and `GET` for any method.
fn primary_method(route: &Route) -> String {
    let method = route
        .methods
        .iter()
        .find(|method| *method != "HEAD")
        .or(route.methods.first())
        .map_or("GET", String::as_str);

    if method == "ANY" {
        "get".to_owned()
    } else {
        method.to_lowercase()
    }
}

fn parameter_type(parameter: &Parameter) -> String {
    match &parameter.key {
        _ if parameter.wildcard => "string | number".to_owned(),
        Some(key) if key != "id" => format!("RouteParameter<{}>", string(key)),
        _ => "RouteParameter".to_owned(),
    }
}

fn route_function(code: &mut Code, handler: &str, route: &Route) {
    let name = identifier(handler);
    let method = primary_method(route);
    let methods: Vec<String> = route.methods.iter().map(|method| method.to_lowercase()).collect();

    let (args, call, source) = if route.parameters.is_empty() {
        (String::new(), "options", "{}")
    } else {
        let optional = if route.parameters.iter().all(|parameter| parameter.optional) {
            "?"
        } else {
            ""
        };
        let fields: Vec<String> = route
            .parameters
            .iter()
            .map(|parameter| {
                let optional = if parameter.optional { "?" } else { "" };
                format!(
                    "{}{optional}: {}",
                    crate::typescript::property_key(&parameter.name),
                    parameter_type(parameter)
                )
            })
            .collect();
        (
            format!("args{optional}: {{ {} }}, ", fields.join("; ")),
            "args, options",
            "args",
        )
    };

    let keys: Vec<String> = route
        .parameters
        .iter()
        .filter(|parameter| !parameter.wildcard)
        .filter_map(|parameter| {
            let key = parameter.key.as_deref().filter(|key| *key != "id")?;
            Some(format!(
                "{}: {}",
                crate::typescript::property_key(&parameter.name),
                string(key)
            ))
        })
        .collect();

    let mut definition = vec![
        format!(
            "methods: [{}]",
            methods
                .iter()
                .map(|method| string(method))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        format!("url: {}", string(&route.uri)),
    ];
    if let Some(domain) = &route.domain {
        definition.push(format!("domain: {}", string(domain)));
    }
    if !keys.is_empty() {
        definition.push(format!("keys: {{ {} }}", keys.join(", ")));
    }

    let variant = |verb: &str| {
        format!(
            "({args}options?: RouteOptions): RouteDefinition<{verb}> => ({{ url: {name}.url({call}), method: {verb} }})",
            verb = string(verb),
        )
    };

    code.doc(&format!(
        "`{} {}`\n@see {}",
        route.methods.join("|"),
        route.uri,
        route.handler
    ));
    code.block(format!("export const {name} = Object.assign("), ")", |code| {
        code.line(format!("{},", variant(&method)));
        code.block("{", "},", |code| {
            code.line(format!("definition: {{ {} }} as const,", definition.join(", ")));
            code.line(format!(
                "url: ({args}options?: RouteOptions): string => buildUrl({name}.definition, {source}, options),"
            ));
            // Inertia never sends `HEAD`, and `ANY` already falls back to the default call.
            for verb in methods.iter().filter(|verb| *verb != "any" && *verb != "head") {
                code.line(format!("{verb}: {},", variant(verb)));
            }
        });
    });
}
