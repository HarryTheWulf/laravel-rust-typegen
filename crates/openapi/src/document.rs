use std::collections::{BTreeMap, BTreeSet, HashMap};

use laravel::routing::RouteInfo;
use serde_json::{Map, Value, json};

use crate::Generator;
use crate::endpoint::{Content, Endpoint, Operation, PathParameter, reason};

/// The OpenAPI version a document declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Version {
    /// OpenAPI 3.1, whose schemas are JSON Schema 2020-12.
    #[default]
    V3_1,
    /// OpenAPI 3.0, for tools that read only it: `nullable` instead of `null` types.
    V3_0,
}

/// What the document says about the API itself, and how authenticated routes authenticate.
///
/// ```ignore
/// OpenApi::new()
///     .title("Artisan Lab")
///     .version("1.0.0")
///     .server("https://api.example.com", "Production")
/// ```
#[derive(Debug, Clone)]
pub struct OpenApi {
    title: Option<String>,
    version: String,
    description: Option<String>,
    servers: Vec<(String, Option<String>)>,
    openapi: Version,
    security_schemes: BTreeMap<String, Value>,
    security: Option<String>,
    undocumented: bool,
}

impl Default for OpenApi {
    fn default() -> Self {
        Self::new()
    }
}

/// A route as the document reads it, from [`RouteInfo`].
#[derive(Debug, Clone)]
pub struct Route {
    pub methods: Vec<String>,
    pub uri: String,
    pub domain: Option<String>,
    /// The path of the handler, such as `app::http::handlers::users::show`.
    pub handler: String,
    /// The type names of the route's middleware.
    pub middleware: Vec<String>,
}

impl From<&RouteInfo> for Route {
    fn from(route: &RouteInfo) -> Self {
        Self {
            methods: route.methods.clone(),
            uri: route.uri.clone(),
            domain: route.domain.clone(),
            handler: route.handler.clone(),
            middleware: route.middleware.clone(),
        }
    }
}

/// A generated OpenAPI document, with what it couldn't describe.
#[derive(Debug, Clone)]
pub struct Document {
    pub json: Value,
    pub warnings: Vec<String>,
}

impl OpenApi {
    pub fn new() -> Self {
        Self {
            title: None,
            version: "1.0.0".into(),
            description: None,
            servers: Vec::new(),
            openapi: Version::V3_1,
            security_schemes: BTreeMap::new(),
            security: None,
            undocumented: true,
        }
    }

    /// The API's name. Defaults to the application's name.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn server(mut self, url: impl Into<String>, description: impl Into<String>) -> Self {
        self.servers.push((
            url.into(),
            Some(description.into()).filter(|text: &String| !text.is_empty()),
        ));
        self
    }

    pub fn openapi(mut self, version: Version) -> Self {
        self.openapi = version;
        self
    }

    /// Declares the security scheme `name` and uses it for routes behind `Authenticate`,
    /// instead of an HTTP bearer token.
    pub fn security_scheme(mut self, name: impl Into<String>, scheme: Value) -> Self {
        let name = name.into();
        self.security_schemes.insert(name.clone(), scheme);
        self.security = Some(name);
        self
    }

    /// Leaves out routes whose handler has no `#[openapi::operation]`, instead of documenting
    /// their paths alone.
    pub fn only_documented(mut self) -> Self {
        self.undocumented = false;
        self
    }

    /// Builds the document from the application's routes. `handlers` is the module prefix that
    /// names operations, such as `app::http::handlers::`; routes outside it are left out.
    pub fn document<'a>(&self, routes: impl IntoIterator<Item = &'a RouteInfo>, handlers: &str) -> Document {
        let routes: Vec<Route> = routes.into_iter().map(Route::from).collect();
        self.document_routes(&routes, handlers)
    }

    /// Builds the document from routes described as [`Route`]s.
    pub fn document_routes(&self, routes: &[Route], handlers: &str) -> Document {
        let operations: HashMap<&str, &Operation> = inventory::iter::<Operation>
            .into_iter()
            .map(|operation| (operation.handler, operation))
            .collect();

        let mut generator = Generator::new();
        let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        let mut warnings = Vec::new();
        let mut ids: BTreeMap<String, usize> = BTreeMap::new();
        let mut tags = BTreeSet::new();
        let mut authenticated_routes = false;
        let mut built = Vec::new();

        for route in routes {
            let Some(name) = route
                .handler
                .strip_prefix(handlers)
                .filter(|path| !path.is_empty() && !path.contains(['{', ' ']))
            else {
                continue;
            };
            let name = name.replace("::", ".");
            let operation = operations.get(route.handler.as_str()).copied();

            if operation.is_some_and(|operation| operation.hidden) {
                continue;
            }
            if operation.is_none() {
                if !self.undocumented {
                    continue;
                }
                warnings.push(format!(
                    "`{name}` has no #[openapi::operation], so only its path is documented"
                ));
            }

            for method in methods(&route.methods) {
                built.push((route, name.clone(), method, operation));
            }
        }

        for (route, name, method, operation) in built {
            let (path, parameters) = path(&route.uri, route.domain.as_deref());
            let mut endpoint = Endpoint::new(&mut generator, parameters);

            if let Some(operation) = operation {
                (operation.describe)(&mut endpoint);
            }

            let middleware = |needle: &str| route.middleware.iter().any(|name| name.contains(needle));
            if middleware("Authenticate") && !middleware("RedirectIfAuthenticated") {
                endpoint.authenticated();
            }
            if middleware("RequireVerifiedEmail") || middleware("ValidateSignature") || middleware("Authorize") {
                endpoint.authorized();
            }
            authenticated_routes |= endpoint.authenticated;

            let mut object = Map::new();
            let tag_list: Vec<String> = match operation
                .map(|operation| operation.tags)
                .filter(|tags| !tags.is_empty())
            {
                Some(custom) => custom.iter().map(|tag| (*tag).to_owned()).collect(),
                None => vec![tag(&name)],
            };
            tags.extend(tag_list.iter().cloned());
            object.insert("tags".into(), json!(tag_list));

            if let Some(summary) = operation.and_then(|operation| operation.summary) {
                object.insert("summary".into(), json!(summary));
            }
            if let Some(description) = operation.and_then(|operation| operation.description) {
                object.insert("description".into(), json!(description));
            }

            let base_id = operation
                .and_then(|operation| operation.operation_id)
                .map(str::to_owned)
                .unwrap_or_else(|| camel(&name));
            let count = ids.entry(base_id.clone()).or_default();
            *count += 1;
            let operation_id = if *count == 1 {
                base_id
            } else {
                format!("{base_id}{}", pascal(method))
            };
            object.insert("operationId".into(), json!(operation_id));

            let mut parameters: Vec<Value> = endpoint
                .path
                .iter()
                .map(|parameter| {
                    let mut value = json!({
                        "name": parameter.name,
                        "in": "path",
                        "required": true,
                        "schema": parameter.schema,
                    });
                    if let Some(description) = &parameter.description {
                        value["description"] = json!(description);
                    }
                    value
                })
                .collect();
            parameters.extend(endpoint.query.iter().cloned());
            parameters.extend(endpoint.headers.iter().cloned());
            if !parameters.is_empty() {
                object.insert("parameters".into(), Value::Array(parameters));
            }

            if let Some(body) = &endpoint.body
                && method != "get"
                && method != "delete"
            {
                object.insert("requestBody".into(), request_body(body));
            }

            let mut responses: BTreeMap<String, Value> = BTreeMap::new();
            if !endpoint.described_response {
                if operation.is_some() {
                    warnings.push(format!(
                        "`{name}` returns a type #[openapi::operation] can't describe; name it with `response = Type`"
                    ));
                }
                responses.insert("200".into(), json!({ "description": "OK" }));
            }
            for (status, response) in &endpoint.responses {
                let mut value = json!({ "description": response.description });
                if let Some(content) = &response.content {
                    let mut media = Map::new();
                    if let Some(schema) = &content.schema {
                        media.insert("schema".into(), schema.clone());
                    }
                    value["content"] = json!({ content.media_type.clone(): media });
                }
                responses.insert(status.to_string(), value);
            }

            let mut errors: BTreeSet<u16> = BTreeSet::new();
            if endpoint.authenticated {
                errors.insert(401);
            }
            if endpoint.authorized {
                errors.insert(403);
            }
            if endpoint.validated {
                errors.insert(422);
            }
            if middleware("Throttle") {
                errors.insert(429);
            }
            if endpoint.fails {
                errors.insert(500);
            }
            let declared = operation.map(|operation| operation.responses).unwrap_or_default();
            errors.extend(declared.iter().map(|(status, _)| *status));

            for status in errors {
                if responses.contains_key(&status.to_string()) {
                    continue;
                }
                let description = declared
                    .iter()
                    .find(|(declared, _)| *declared == status)
                    .and_then(|(_, description)| *description)
                    .unwrap_or_else(|| reason(status));
                let schema = if status == 422 { "ValidationError" } else { "Error" };
                responses.insert(
                    status.to_string(),
                    json!({
                        "description": description,
                        "content": {
                            "application/json": {
                                "schema": { "$ref": format!("#/components/schemas/{schema}") },
                            },
                        },
                    }),
                );
            }
            object.insert("responses".into(), json!(responses));

            if endpoint.authenticated {
                let scheme = self.security.clone().unwrap_or_else(|| "bearerAuth".into());
                object.insert("security".into(), json!([{ scheme: [] }]));
            }
            if operation.is_some_and(|operation| operation.deprecated) {
                object.insert("deprecated".into(), json!(true));
            }

            paths
                .entry(path)
                .or_default()
                .insert(method.to_owned(), Value::Object(object));
        }

        let mut document = json!({
            "openapi": "3.1.0",
            "info": self.info(),
            "paths": paths,
        });
        if !self.servers.is_empty() {
            document["servers"] = self
                .servers
                .iter()
                .map(|(url, description)| match description {
                    Some(description) => json!({ "url": url, "description": description }),
                    None => json!({ "url": url }),
                })
                .collect();
        }
        if !tags.is_empty() {
            document["tags"] = tags.iter().map(|tag| json!({ "name": tag })).collect();
        }

        let mut schemas = generator.finish(&mut document);
        schemas.insert(
            "Error".into(),
            json!({
                "type": "object",
                "properties": { "message": { "type": "string" } },
                "required": ["message"],
            }),
        );
        schemas.insert(
            "ValidationError".into(),
            json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" },
                    "errors": {
                        "type": "object",
                        "additionalProperties": { "type": "array", "items": { "type": "string" } },
                    },
                },
                "required": ["message", "errors"],
            }),
        );
        schemas.sort_keys();

        let mut components = Map::new();
        components.insert("schemas".into(), Value::Object(schemas));
        let mut security_schemes: Map<String, Value> = self.security_schemes.clone().into_iter().collect();
        if authenticated_routes && self.security.is_none() {
            security_schemes.insert("bearerAuth".into(), json!({ "type": "http", "scheme": "bearer" }));
        }
        if !security_schemes.is_empty() {
            components.insert("securitySchemes".into(), Value::Object(security_schemes));
        }
        document["components"] = Value::Object(components);

        if self.openapi == Version::V3_0 {
            crate::downgrade::to_3_0(&mut document);
        }

        warnings.extend(generator.take_warnings());
        Document {
            json: document,
            warnings,
        }
    }

    fn info(&self) -> Value {
        let title = self.title.clone().unwrap_or_else(|| laravel::config().app.name.clone());
        let mut info = json!({ "title": title, "version": self.version });
        if let Some(description) = &self.description {
            info["description"] = json!(description);
        }
        info
    }
}

fn request_body(body: &Content) -> Value {
    let mut media = Map::new();
    if let Some(schema) = &body.schema {
        media.insert("schema".into(), schema.clone());
    }
    json!({ "required": true, "content": { body.media_type.clone(): media } })
}

fn methods(methods: &[String]) -> Vec<&'static str> {
    let mut found = Vec::new();
    for method in methods {
        let method: &[&'static str] = match method.to_ascii_uppercase().as_str() {
            "GET" => &["get"],
            "POST" => &["post"],
            "PUT" => &["put"],
            "PATCH" => &["patch"],
            "DELETE" => &["delete"],
            "ANY" => &["get", "post", "put", "patch", "delete"],
            _ => &[],
        };
        for method in method {
            if !found.contains(method) {
                found.push(*method);
            }
        }
    }
    found
}

/// The OpenAPI path of a route's URI, `/posts/{post}` for `/posts/{post:slug}`, and its
/// parameters, typed as strings until an extractor types them.
fn path(uri: &str, domain: Option<&str>) -> (String, Vec<PathParameter>) {
    let mut path = String::new();
    let mut parameters = Vec::new();
    let mut rest = uri;

    while let Some(start) = rest.find('{') {
        path.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        let inner = &rest[start + 1..start + end];
        let name = inner
            .trim_start_matches('*')
            .trim_end_matches('?')
            .split(':')
            .next()
            .unwrap_or_default()
            .to_owned();
        path.push('{');
        path.push_str(&name);
        path.push('}');
        parameters.push(PathParameter {
            name,
            schema: json!({ "type": "string" }),
            description: None,
        });
        rest = &rest[start + end + 1..];
    }
    path.push_str(rest);

    if !path.starts_with('/') {
        path.insert(0, '/');
    }

    let _ = domain;
    (path, parameters)
}

fn tag(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((module, _)) => module.to_owned(),
        None => "default".to_owned(),
    }
}

fn camel(name: &str) -> String {
    let mut camel = String::new();
    let mut upper = false;
    for character in name.chars() {
        if character == '.' || character == '_' || character == '-' {
            upper = !camel.is_empty();
        } else if upper {
            camel.extend(character.to_uppercase());
            upper = false;
        } else {
            camel.push(character);
        }
    }
    camel
}

fn pascal(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_converts_route_patterns_to_openapi_paths() {
        let (path, parameters) = path("/posts/{post:slug}/files/{*rest}/{page?}", None);
        assert_eq!(path, "/posts/{post}/files/{rest}/{page}");
        let names: Vec<_> = parameters.iter().map(|parameter| parameter.name.as_str()).collect();
        assert_eq!(names, ["post", "rest", "page"]);
    }

    #[test]
    fn it_names_operations_in_camel_case() {
        assert_eq!(camel("intake_bookings.store"), "intakeBookingsStore");
        assert_eq!(tag("admin.users.index"), "admin.users");
        assert_eq!(tag("me"), "default");
    }

    #[test]
    fn it_lists_methods_without_head() {
        assert_eq!(methods(&["GET".into(), "HEAD".into()]), ["get"]);
    }
}
