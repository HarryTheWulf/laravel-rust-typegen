use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, LinkedList, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::rc::Rc;
use std::sync::Arc;

use laravel::http::{Created, Download, File, Json, NoContent, Query, QueryInput, Redirect, UploadedFile};
use laravel::routing::{Bound, Params, RouteModel};
use laravel::validation::{Sometimes, Valid, ValidRequest, ValidatesRequest};
use serde_json::{Value, json};

use crate::endpoint::{Access, Endpoint, RequestPart, ResponsePart};
use crate::generator::Mode;
use crate::json::nullable;
use crate::{Generator, Schema};

macro_rules! schema {
    ($($ty:ty => $schema:expr),+ $(,)?) => { $(
        impl Schema for $ty {
            fn schema(_: &mut Generator) -> Value {
                $schema
            }
        }
    )+ };
}

schema! {
    bool => json!({ "type": "boolean" }),
    i8 => json!({ "type": "integer", "format": "int32", "minimum": i8::MIN, "maximum": i8::MAX }),
    i16 => json!({ "type": "integer", "format": "int32", "minimum": i16::MIN, "maximum": i16::MAX }),
    i32 => json!({ "type": "integer", "format": "int32" }),
    i64 => json!({ "type": "integer", "format": "int64" }),
    i128 => json!({ "type": "integer" }),
    isize => json!({ "type": "integer", "format": "int64" }),
    u8 => json!({ "type": "integer", "format": "int32", "minimum": 0, "maximum": u8::MAX }),
    u16 => json!({ "type": "integer", "format": "int32", "minimum": 0, "maximum": u16::MAX }),
    u32 => json!({ "type": "integer", "format": "int64", "minimum": 0, "maximum": u32::MAX }),
    u64 => json!({ "type": "integer", "format": "int64", "minimum": 0 }),
    u128 => json!({ "type": "integer", "minimum": 0 }),
    usize => json!({ "type": "integer", "format": "int64", "minimum": 0 }),
    f32 => json!({ "type": "number", "format": "float" }),
    f64 => json!({ "type": "number", "format": "double" }),
    char => json!({ "type": "string", "minLength": 1, "maxLength": 1 }),
    str => json!({ "type": "string" }),
    String => json!({ "type": "string" }),
    std::path::PathBuf => json!({ "type": "string" }),
    IpAddr => json!({ "type": "string", "description": "An IPv4 or IPv6 address." }),
    Ipv4Addr => json!({ "type": "string", "format": "ipv4" }),
    Ipv6Addr => json!({ "type": "string", "format": "ipv6" }),
    () => json!({ "type": "null" }),
    Value => json!({}),
    serde_json::Map<String, Value> => json!({ "type": "object", "additionalProperties": {} }),
    laravel::str::Uuid => json!({ "type": "string", "format": "uuid" }),
    laravel::str::Ulid => json!({ "type": "string", "pattern": "^[0-7][0-9A-HJKMNP-TV-Z]{25}$" }),
    laravel::time::Timestamp => json!({ "type": "string", "format": "date-time" }),
    laravel::time::ZonedDateTime => json!({ "type": "string", "format": "date-time" }),
    laravel::time::civil::Date => json!({ "type": "string", "format": "date" }),
    laravel::time::civil::DateTime => json!({ "type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}(:\\d{2}(\\.\\d+)?)?$" }),
    laravel::time::civil::Time => json!({ "type": "string", "pattern": "^\\d{2}:\\d{2}(:\\d{2}(\\.\\d+)?)?$" }),
    laravel::time::Span => json!({ "type": "string", "format": "duration" }),
    laravel::time::SignedDuration => json!({ "type": "string", "format": "duration" }),
    laravel::numeric::Decimal => json!({ "type": "string", "pattern": "^-?\\d+(\\.\\d+)?$" }),
    laravel::hash::Password => json!({ "type": "string", "format": "password" }),
    UploadedFile => json!({ "type": "string", "format": "binary" }),
}

impl Schema for laravel::time::Weekday {
    fn name() -> Option<String> {
        Some("Weekday".into())
    }

    fn schema(_: &mut Generator) -> Value {
        json!({
            "type": "string",
            "enum": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
        })
    }
}

impl<T: Schema> Schema for Option<T> {
    fn schema(generator: &mut Generator) -> Value {
        nullable(generator.subschema::<T>())
    }

    fn __optional(mode: Mode) -> bool {
        mode == Mode::Input || T::__optional(mode)
    }
}

impl<T: Schema> Schema for Sometimes<T> {
    fn schema(generator: &mut Generator) -> Value {
        generator.subschema::<T>()
    }

    fn __optional(_: Mode) -> bool {
        true
    }
}

macro_rules! forward {
    ($($ty:ty),+ $(,)?) => { $(
        impl<T: Schema + ?Sized> Schema for $ty {
            fn name() -> Option<String> {
                T::name()
            }

            fn schema(generator: &mut Generator) -> Value {
                T::schema(generator)
            }

            fn __optional(mode: Mode) -> bool {
                T::__optional(mode)
            }
        }
    )+ };
}

forward!(Box<T>, Rc<T>, Arc<T>, &T, &mut T);

impl<T: Schema + ToOwned + ?Sized> Schema for Cow<'_, T> {
    fn name() -> Option<String> {
        T::name()
    }

    fn schema(generator: &mut Generator) -> Value {
        T::schema(generator)
    }
}

macro_rules! list {
    ($($ty:ty => $unique:expr),+ $(,)?) => { $(
        impl<T: Schema> Schema for $ty {
            fn schema(generator: &mut Generator) -> Value {
                let mut schema = json!({ "type": "array", "items": generator.subschema::<T>() });
                if $unique {
                    schema["uniqueItems"] = json!(true);
                }
                schema
            }
        }
    )+ };
}

list!(Vec<T> => false, VecDeque<T> => false, LinkedList<T> => false, [T] => false, BTreeSet<T> => true);

impl<T: Schema, S> Schema for HashSet<T, S> {
    fn schema(generator: &mut Generator) -> Value {
        json!({ "type": "array", "items": generator.subschema::<T>(), "uniqueItems": true })
    }
}

impl<T: Schema, const N: usize> Schema for [T; N] {
    fn schema(generator: &mut Generator) -> Value {
        json!({ "type": "array", "items": generator.subschema::<T>(), "minItems": N, "maxItems": N })
    }
}

impl<K, V: Schema> Schema for BTreeMap<K, V> {
    fn schema(generator: &mut Generator) -> Value {
        json!({ "type": "object", "additionalProperties": generator.subschema::<V>() })
    }
}

impl<K, V: Schema, S> Schema for HashMap<K, V, S> {
    fn schema(generator: &mut Generator) -> Value {
        json!({ "type": "object", "additionalProperties": generator.subschema::<V>() })
    }
}

macro_rules! tuples {
    ($(($($name:ident),+)),+ $(,)?) => { $(
        impl<$($name: Schema),+> Schema for ($($name,)+) {
            fn schema(generator: &mut Generator) -> Value {
                crate::object::tuple(vec![$(generator.subschema::<$name>()),+])
            }
        }
    )+ };
}

tuples!(
    (A),
    (A, B),
    (A, B, C),
    (A, B, C, D),
    (A, B, C, D, E),
    (A, B, C, D, E, F)
);

impl<T: Schema> Schema for Json<T> {
    fn name() -> Option<String> {
        T::name()
    }

    fn schema(generator: &mut Generator) -> Value {
        T::schema(generator)
    }
}

fn link_schema(generator: &mut Generator) -> Value {
    struct PaginationLink;
    impl Schema for PaginationLink {
        fn name() -> Option<String> {
            Some("PaginationLink".into())
        }

        fn schema(_: &mut Generator) -> Value {
            json!({
                "type": "object",
                "properties": {
                    "url": { "type": ["string", "null"] },
                    "label": { "type": "string" },
                    "page": { "type": ["integer", "null"], "format": "int64", "minimum": 0 },
                    "active": { "type": "boolean" },
                },
                "required": ["url", "label", "active"],
            })
        }
    }
    generator.subschema::<PaginationLink>()
}

fn paginated_name<T: Schema>(prefix: &str) -> Option<String> {
    Some(format!("{prefix}{}", T::name().unwrap_or_else(|| "Value".into())))
}

impl<T: Schema> Schema for laravel::pagination::Paginator<T> {
    fn name() -> Option<String> {
        paginated_name::<T>("Paginated")
    }

    fn schema(generator: &mut Generator) -> Value {
        let item = generator.subschema::<T>();
        let link = link_schema(generator);
        let count = json!({ "type": "integer", "format": "int64", "minimum": 0 });
        let maybe_count = json!({ "type": ["integer", "null"], "format": "int64", "minimum": 0 });
        let url = json!({ "type": "string" });
        let maybe_url = json!({ "type": ["string", "null"] });
        json!({
            "type": "object",
            "properties": {
                "current_page": count,
                "data": { "type": "array", "items": item },
                "first_page_url": url,
                "from": maybe_count,
                "last_page": count,
                "last_page_url": url,
                "links": { "type": "array", "items": link },
                "next_page_url": maybe_url,
                "path": url,
                "per_page": count,
                "prev_page_url": maybe_url,
                "to": maybe_count,
                "total": count,
            },
            "required": [
                "current_page", "data", "first_page_url", "from", "last_page", "last_page_url", "links",
                "next_page_url", "path", "per_page", "prev_page_url", "to", "total",
            ],
        })
    }
}

impl<T: Schema> Schema for laravel::pagination::SimplePaginator<T> {
    fn name() -> Option<String> {
        paginated_name::<T>("SimplePaginated")
    }

    fn schema(generator: &mut Generator) -> Value {
        let item = generator.subschema::<T>();
        let count = json!({ "type": "integer", "format": "int64", "minimum": 0 });
        let maybe_count = json!({ "type": ["integer", "null"], "format": "int64", "minimum": 0 });
        let url = json!({ "type": "string" });
        let maybe_url = json!({ "type": ["string", "null"] });
        json!({
            "type": "object",
            "properties": {
                "current_page": count,
                "current_page_url": url,
                "data": { "type": "array", "items": item },
                "first_page_url": url,
                "from": maybe_count,
                "next_page_url": maybe_url,
                "path": url,
                "per_page": count,
                "prev_page_url": maybe_url,
                "to": maybe_count,
            },
            "required": [
                "current_page", "current_page_url", "data", "first_page_url", "from", "next_page_url", "path",
                "per_page", "prev_page_url", "to",
            ],
        })
    }
}

#[cfg(feature = "database")]
impl<T: Schema> Schema for laravel::pagination::CursorPaginator<T> {
    fn name() -> Option<String> {
        paginated_name::<T>("CursorPaginated")
    }

    fn schema(generator: &mut Generator) -> Value {
        let item = generator.subschema::<T>();
        let maybe = json!({ "type": ["string", "null"] });
        json!({
            "type": "object",
            "properties": {
                "data": { "type": "array", "items": item },
                "path": { "type": "string" },
                "per_page": { "type": "integer", "format": "int64", "minimum": 0 },
                "next_cursor": maybe,
                "next_page_url": maybe,
                "prev_cursor": maybe,
                "prev_page_url": maybe,
            },
            "required": ["data", "path", "per_page", "next_cursor", "next_page_url", "prev_cursor", "prev_page_url"],
        })
    }
}

#[cfg(feature = "database")]
mod relations {
    use laravel::model::{
        BelongsTo, BelongsToMany, HasMany, HasManyThrough, HasOne, HasOneThrough, JoinItem, MorphMany, MorphOne,
        MorphToMany, MorphedByMany,
    };
    use serde_json::{Value, json};

    use crate::object::Object;
    use crate::{Generator, Schema};

    macro_rules! single {
        ($($relation:ident),+) => { $(
            impl<T: Schema> Schema for $relation<T> {
                fn schema(generator: &mut Generator) -> Value {
                    generator.subschema::<T>()
                }

                fn __flatten(generator: &mut Generator, object: &mut Object, key: &str) {
                    let schema = generator.subschema::<T>();
                    object.property(key, schema, false);
                }
            }
        )+ };
    }

    macro_rules! list {
        ($($relation:ident),+) => { $(
            impl<T: Schema> Schema for $relation<T> {
                fn schema(generator: &mut Generator) -> Value {
                    json!({ "type": "array", "items": generator.subschema::<T>() })
                }

                fn __flatten(generator: &mut Generator, object: &mut Object, key: &str) {
                    let schema = json!({ "type": "array", "items": generator.subschema::<T>() });
                    object.property(key, schema, false);
                }
            }
        )+ };
    }

    macro_rules! joined {
        ($($relation:ident),+) => { $(
            impl<T, J: JoinItem<T>> Schema for $relation<T, J>
            where
                J::Item: Schema,
            {
                fn schema(generator: &mut Generator) -> Value {
                    json!({ "type": "array", "items": generator.subschema::<J::Item>() })
                }

                fn __flatten(generator: &mut Generator, object: &mut Object, key: &str) {
                    let schema = json!({ "type": "array", "items": generator.subschema::<J::Item>() });
                    object.property(key, schema, false);
                }
            }
        )+ };
    }

    single!(BelongsTo, HasOne, MorphOne, HasOneThrough);
    list!(HasMany, HasManyThrough, MorphMany);
    joined!(BelongsToMany, MorphToMany, MorphedByMany);
}

impl<T: Schema> RequestPart for Params<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.path_parameters_of::<T>();
    }
}

impl<T: RouteModel> RequestPart for Bound<T>
where
    T::Key: Schema,
{
    fn describe(endpoint: &mut Endpoint<'_>) {
        let schema = endpoint
            .generator
            .with_mode(Mode::Input, |generator| generator.subschema::<T::Key>());
        endpoint.path_parameter(T::PARAMETER, schema);
    }
}

impl<T: QueryInput + Schema> RequestPart for Query<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.query_of::<T>();
        endpoint.validated();
    }
}

fn validated_body<T: Schema>(endpoint: &mut Endpoint<'_>) {
    endpoint.body_of::<T>();
    endpoint.validated();
    match T::__access() {
        Some(Access::Authenticated) => endpoint.authenticated(),
        Some(Access::Authorized) => endpoint.authorized(),
        _ => {}
    }
}

impl<T: ValidatesRequest + Schema> RequestPart for Valid<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        validated_body::<T>(endpoint);
    }
}

impl<T: ValidatesRequest + Schema> RequestPart for ValidRequest<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        validated_body::<T>(endpoint);
    }
}

impl<T: Schema> RequestPart for Json<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.body_of::<T>();
        endpoint.validated();
    }
}

impl<U> RequestPart for laravel::auth::Authenticated<U> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.authenticated();
    }
}

impl<T: Schema> ResponsePart for Json<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response_of::<T>(200);
    }
}

impl<T: Schema> ResponsePart for Created<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response_of::<T>(201);
    }
}

impl<T: Schema> ResponsePart for laravel::pagination::Paginator<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response_of::<Self>(200);
    }
}

impl<T: Schema> ResponsePart for laravel::pagination::SimplePaginator<T> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response_of::<Self>(200);
    }
}

impl ResponsePart for NoContent {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.empty_response(204);
    }
}

impl ResponsePart for () {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.empty_response(200);
    }
}

impl ResponsePart for Redirect {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.empty_response(302);
    }
}

impl ResponsePart for String {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(200, "text/plain", Some(json!({ "type": "string" })));
    }
}

impl ResponsePart for &'static str {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(200, "text/plain", Some(json!({ "type": "string" })));
    }
}

impl ResponsePart for laravel::view::Html {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(200, "text/html", Some(json!({ "type": "string" })));
    }
}

impl ResponsePart for Download {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(
            200,
            "application/octet-stream",
            Some(json!({ "type": "string", "format": "binary" })),
        );
    }
}

impl ResponsePart for File {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(
            200,
            "application/octet-stream",
            Some(json!({ "type": "string", "format": "binary" })),
        );
    }
}

impl ResponsePart for laravel::http::sse::EventStream {
    fn describe(endpoint: &mut Endpoint<'_>) {
        endpoint.response(200, "text/event-stream", Some(json!({ "type": "string" })));
    }
}

impl<T: ResponsePart, E> ResponsePart for Result<T, E> {
    fn describe(endpoint: &mut Endpoint<'_>) {
        T::describe(endpoint);
        endpoint.fallible();
    }
}
