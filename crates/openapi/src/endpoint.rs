use std::collections::BTreeMap;
use std::marker::PhantomData;

use serde_json::{Map, Value, json};

use crate::generator::Mode;
use crate::json::core_mut;
use crate::{Generator, Schema};

/// What a request input lets through, from `#[validate(anyone)]`, `#[validate(authenticated)]`,
/// or `#[validate(authorize(..))]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Anyone,
    Authenticated,
    Authorized,
}

/// A path parameter of the route being described.
#[derive(Debug, Clone)]
pub struct PathParameter {
    pub name: String,
    pub schema: Value,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Content {
    pub media_type: String,
    pub schema: Option<Value>,
}

#[derive(Debug, Clone)]
pub(crate) struct Response {
    pub description: String,
    pub content: Option<Content>,
}

/// One route's operation while its handler's extractors and return type describe it.
///
/// Implement [`RequestPart`] or [`ResponsePart`] for your own extractors and responses to
/// describe them with these methods.
#[derive(Debug)]
pub struct Endpoint<'a> {
    pub generator: &'a mut Generator,
    pub(crate) path: Vec<PathParameter>,
    pub(crate) query: Vec<Value>,
    pub(crate) headers: Vec<Value>,
    pub(crate) body: Option<Content>,
    pub(crate) responses: BTreeMap<u16, Response>,
    pub(crate) authenticated: bool,
    pub(crate) authorized: bool,
    pub(crate) validated: bool,
    pub(crate) fails: bool,
    pub(crate) described_response: bool,
}

impl<'a> Endpoint<'a> {
    pub(crate) fn new(generator: &'a mut Generator, path: Vec<PathParameter>) -> Self {
        Self {
            generator,
            path,
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
            responses: BTreeMap::new(),
            authenticated: false,
            authorized: false,
            validated: false,
            fails: false,
            described_response: false,
        }
    }

    /// The names of the route's path parameters, in order.
    pub fn path_parameters(&self) -> impl Iterator<Item = &str> {
        self.path.iter().map(|parameter| parameter.name.as_str())
    }

    /// Types the path parameter `name`.
    pub fn path_parameter(&mut self, name: &str, schema: Value) {
        if let Some(parameter) = self.path.iter_mut().find(|parameter| parameter.name == name) {
            parameter.description = schema.get("description").and_then(Value::as_str).map(str::to_owned);
            parameter.schema = schema;
        }
    }

    /// Types the path parameters from `T`, as `Params<T>` reads them: by name from a struct, in
    /// order from a tuple, and the last parameter from anything else.
    pub fn path_parameters_of<T: Schema + ?Sized>(&mut self) {
        let schema = self
            .generator
            .with_mode(Mode::Input, |generator| generator.inline::<T>());

        if let Some(Value::Object(properties)) = schema.get("properties") {
            for (name, property) in properties.clone() {
                let property = self.resolved(property);
                self.path_parameter(&name, property);
            }
            return;
        }

        if let Some(Value::Array(items)) = schema.get("prefixItems") {
            let names: Vec<String> = self.path.iter().map(|parameter| parameter.name.clone()).collect();
            for (name, item) in names.iter().rev().zip(items.clone().into_iter().rev()) {
                self.path_parameter(name, item);
            }
            return;
        }

        if let Some(last) = self.path.last().map(|parameter| parameter.name.clone()) {
            self.path_parameter(&last, schema);
        }
    }

    /// Adds a query parameter for each property of `T`, as `Query<T>` reads them.
    pub fn query_of<T: Schema + ?Sized>(&mut self) {
        let schema = self
            .generator
            .with_mode(Mode::Input, |generator| generator.inline::<T>());
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|keys| keys.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();

        let Some(Value::Object(properties)) = schema.get("properties") else {
            self.generator.warn(format!(
                "`{}` isn't a struct, so it can't describe query parameters",
                std::any::type_name::<T>()
            ));
            return;
        };

        for (name, property) in properties {
            self.query_parameter(name, property.clone(), required.contains(&name.as_str()));
        }
    }

    /// Adds the query parameter `name`.
    pub fn query_parameter(&mut self, name: &str, schema: Value, required: bool) {
        let mut parameter = Map::new();
        parameter.insert("name".into(), json!(name));
        parameter.insert("in".into(), json!("query"));
        if let Some(description) = schema.get("description") {
            parameter.insert("description".into(), description.clone());
        }
        parameter.insert("required".into(), json!(required));
        if schema.get("deprecated") == Some(&json!(true)) {
            parameter.insert("deprecated".into(), json!(true));
        }
        let is_array = crate::json::primary_type(core_mut(&mut schema.clone())) == Some("array");
        if is_array {
            parameter.insert("style".into(), json!("form"));
            parameter.insert("explode".into(), json!(true));
        }
        parameter.insert("schema".into(), schema);
        self.query.retain(|existing| existing["name"] != json!(name));
        self.query.push(Value::Object(parameter));
    }

    /// Adds the request header `name`.
    pub fn header(&mut self, name: &str, schema: Value, required: bool) {
        self.headers
            .push(json!({ "name": name, "in": "header", "required": required, "schema": schema }));
    }

    /// Reads the request body as `T`: JSON, or `multipart/form-data` when it holds files.
    pub fn body_of<T: Schema + ?Sized>(&mut self) {
        let schema = self
            .generator
            .with_mode(Mode::Input, |generator| generator.subschema::<T>());
        let media_type = if self.has_file(&schema) {
            "multipart/form-data"
        } else {
            "application/json"
        };
        self.body = Some(Content {
            media_type: media_type.to_owned(),
            schema: Some(schema),
        });
    }

    /// Sets the request body.
    pub fn body(&mut self, media_type: &str, schema: Value) {
        self.body = Some(Content {
            media_type: media_type.to_owned(),
            schema: Some(schema),
        });
    }

    /// Responds with `status` and a `T` as JSON.
    pub fn response_of<T: Schema + ?Sized>(&mut self, status: u16) {
        let schema = self
            .generator
            .with_mode(Mode::Output, |generator| generator.subschema::<T>());
        self.response(status, "application/json", Some(schema));
    }

    /// Responds with `status` and, when `schema` is given, a body of `media_type`.
    pub fn response(&mut self, status: u16, media_type: &str, schema: Option<Value>) {
        self.described_response = true;
        self.responses.insert(
            status,
            Response {
                description: reason(status).to_owned(),
                content: Some(Content {
                    media_type: media_type.to_owned(),
                    schema,
                }),
            },
        );
    }

    /// Responds with `status` and no body.
    pub fn empty_response(&mut self, status: u16) {
        self.described_response = true;
        self.responses.insert(
            status,
            Response {
                description: reason(status).to_owned(),
                content: None,
            },
        );
    }

    /// Marks the operation as requiring an authenticated user.
    pub fn authenticated(&mut self) {
        self.authenticated = true;
    }

    /// Marks the operation as checking a policy, so it may respond `403`.
    pub fn authorized(&mut self) {
        self.authorized = true;
    }

    /// Marks the operation as validating input, so it may respond `422`.
    pub fn validated(&mut self) {
        self.validated = true;
    }

    /// Marks the operation as able to fail with a server error.
    pub fn fallible(&mut self) {
        self.fails = true;
    }

    fn resolved(&self, schema: Value) -> Value {
        self.generator.resolve(&schema).cloned().unwrap_or(schema)
    }

    fn has_file(&self, schema: &Value) -> bool {
        let mut stack = vec![schema.clone()];
        let mut seen = 0;
        while let Some(schema) = stack.pop() {
            seen += 1;
            if seen > 256 {
                break;
            }
            if schema.get("format").and_then(Value::as_str) == Some("binary") {
                return true;
            }
            if let Some(resolved) = self.generator.resolve(&schema) {
                stack.push(resolved.clone());
            }
            match schema {
                Value::Object(map) => {
                    stack.extend(map.into_iter().filter(|(key, _)| key != "$ref").map(|(_, value)| value))
                }
                Value::Array(items) => stack.extend(items),
                _ => {}
            }
        }
        false
    }
}

/// A handler argument that adds to its operation, such as `Query<T>` adding query parameters.
pub trait RequestPart {
    fn describe(endpoint: &mut Endpoint<'_>);
}

/// A handler's return type that adds its responses to its operation.
pub trait ResponsePart {
    fn describe(endpoint: &mut Endpoint<'_>);
}

#[doc(hidden)]
pub struct Probe<T: ?Sized>(PhantomData<T>);

impl<T: ?Sized> Probe<T> {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

#[doc(hidden)]
pub trait DescribeRequest {
    fn describe_request(&self, endpoint: &mut Endpoint<'_>);
}

impl<T: RequestPart + ?Sized> DescribeRequest for Probe<T> {
    fn describe_request(&self, endpoint: &mut Endpoint<'_>) {
        T::describe(endpoint);
    }
}

#[doc(hidden)]
pub trait DescribeNoRequest {
    fn describe_request(&self, _: &mut Endpoint<'_>) {}
}

impl<T: ?Sized> DescribeNoRequest for &Probe<T> {}

#[doc(hidden)]
pub trait DescribeResponse {
    fn describe_response(&self, endpoint: &mut Endpoint<'_>);
}

impl<T: ResponsePart + ?Sized> DescribeResponse for Probe<T> {
    fn describe_response(&self, endpoint: &mut Endpoint<'_>) {
        T::describe(endpoint);
    }
}

#[doc(hidden)]
pub trait DescribeNoResponse {
    fn describe_response(&self, _: &mut Endpoint<'_>) {}
}

impl<T: ?Sized> DescribeNoResponse for &Probe<T> {}

/// The request body a handler names with `#[operation(body = T)]`.
#[doc(hidden)]
pub struct Body<T: ?Sized>(PhantomData<T>);

impl<T: Schema + ?Sized> RequestPart for Body<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.body_of::<T>();
    }
}

/// A handler documented with `#[openapi::operation]`.
#[doc(hidden)]
pub struct Operation {
    pub handler: &'static str,
    pub summary: Option<&'static str>,
    pub description: Option<&'static str>,
    pub operation_id: Option<&'static str>,
    pub tags: &'static [&'static str],
    pub deprecated: bool,
    pub hidden: bool,
    pub responses: &'static [(u16, Option<&'static str>)],
    pub describe: fn(&mut Endpoint<'_>),
}

inventory::collect!(Operation);

pub(crate) fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthenticated",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        419 => "Page Expired",
        422 => "Unprocessable Content",
        423 => "Locked",
        429 => "Too Many Requests",
        500 => "Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Response",
    }
}
