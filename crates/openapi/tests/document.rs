#![allow(dead_code)]

use openapi::{OpenApi, Route, Version};
use serde_json::{Value, json};

mod handlers {
    pub mod intakes {
        use laravel::http::{Created, Json, Query, UploadedFile};
        use laravel::prelude::*;
        use laravel::str::Uuid;
        use laravel::time::Timestamp;
        use laravel::validation::{Sometimes, ValidRequest};
        use serde::{Deserialize, Serialize};

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum, openapi::Schema)]
        #[serde(rename_all = "snake_case")]
        pub enum IntakeStep {
            Need,
            Contact,
            Booked,
        }

        #[laravel::input]
        #[derive(openapi::Schema)]
        #[validate(anyone)]
        pub struct NewIntake {
            /// What the visitor needs.
            #[validate(max_length(5000))]
            pub story: Option<String>,
            #[validate(required, email)]
            pub email: Option<String>,
            pub utm: Option<Utm>,
        }

        #[laravel::input]
        #[derive(openapi::Schema)]
        #[validate(anyone)]
        pub struct IntakeChanges {
            #[validate(max_length(5000))]
            pub story: Sometimes<Option<String>>,
            #[validate(one_of("email", "phone"))]
            pub prefer: Option<String>,
            pub step: IntakeStep,
        }

        #[laravel::input]
        #[derive(openapi::Schema)]
        #[validate(anyone)]
        pub struct NewAudio {
            #[validate(required, mimes("audio/*", "video/webm"), max_kilobytes(15360))]
            pub audio: UploadedFile,
            #[validate(min_value(0), max_value(3_600_000))]
            pub duration_ms: Option<i64>,
        }

        #[laravel::query]
        #[derive(openapi::Schema)]
        pub struct Filters {
            #[default = 1]
            #[validate(min_value(1))]
            pub page: u32,
            pub search: Option<String>,
        }

        #[laravel::input]
        #[derive(Clone, Debug, Default, Serialize, openapi::Schema)]
        pub struct Utm {
            pub source: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub medium: Option<String>,
        }

        #[derive(Serialize, openapi::Schema)]
        #[serde(rename_all = "camelCase")]
        pub struct StartedIntake {
            id: Uuid,
            token: String,
            created_at: Timestamp,
            #[serde(skip)]
            secret: String,
        }

        #[derive(Serialize, openapi::Schema)]
        pub struct IntakeState {
            id: Uuid,
            step: IntakeStep,
            utm: Utm,
        }

        #[derive(Serialize, openapi::Schema)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub enum Event {
            Opened { at: Timestamp },
            Closed { reason: String },
            Spam,
        }

        /// Start an intake.
        ///
        /// Returns the token that later requests send.
        #[openapi::operation]
        pub async fn store(input: ValidRequest<NewIntake>) -> laravel::Result<Created<StartedIntake>> {
            let _ = input;
            unimplemented!()
        }

        #[openapi::operation(responses(409 = "The intake is closed"))]
        pub async fn update(
            Params(id): Params<Uuid>,
            input: ValidRequest<IntakeChanges>,
        ) -> laravel::Result<Json<IntakeState>> {
            let _ = (id, input);
            None::<()>.or_abort(404)?;
            unimplemented!()
        }

        #[openapi::operation]
        pub async fn audio(
            Params(id): Params<Uuid>,
            input: ValidRequest<NewAudio>,
        ) -> laravel::Result<Created<IntakeState>> {
            let _ = (id, input);
            unimplemented!()
        }

        #[openapi::operation(tag = "events")]
        pub async fn index(Query(filters): Query<Filters>) -> Json<Vec<Event>> {
            let _ = filters;
            unimplemented!()
        }

        pub async fn undocumented() -> &'static str {
            "ok"
        }
    }
}

fn route(method: &str, uri: &str, handler: &str, middleware: &[&str]) -> Route {
    let mut methods = vec![method.to_owned()];
    if method == "GET" {
        methods.push("HEAD".into());
    }
    Route {
        methods,
        uri: uri.into(),
        domain: None,
        handler: format!("{}::handlers::intakes::{handler}", module_path!()),
        middleware: middleware.iter().map(|name| (*name).to_owned()).collect(),
    }
}

fn routes() -> Vec<Route> {
    vec![
        route("POST", "/intakes", "store", &["laravel::http::middleware::Throttle"]),
        route(
            "PATCH",
            "/intakes/{intake}",
            "update",
            &["laravel::auth::Authenticate<ApiTokens>"],
        ),
        route("POST", "/intakes/{intake}/audio", "audio", &[]),
        route("GET", "/events", "index", &["laravel::auth::Authenticate<ApiTokens>"]),
        route("GET", "/plain", "undocumented", &[]),
    ]
}

fn document(version: Version) -> (Value, Vec<String>) {
    let document = OpenApi::new()
        .title("Test")
        .openapi(version)
        .document_routes(&routes(), &format!("{}::handlers::", module_path!()));
    (document.json, document.warnings)
}

#[test]
fn it_writes_the_snapshot() {
    let (document, _) = document(Version::V3_1);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/openapi.json");
    std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_string_pretty(&document).unwrap() + "\n").unwrap();
    let (document, _) = document_3_0();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/openapi-3.0.json");
    std::fs::write(path, serde_json::to_string_pretty(&document).unwrap() + "\n").unwrap();
}

fn document_3_0() -> (Value, Vec<String>) {
    document(Version::V3_0)
}

#[test]
fn request_bodies_follow_validation_rules() {
    let (document, _) = document(Version::V3_1);
    let schema = &document["components"]["schemas"]["NewIntake"];

    assert_eq!(schema["required"], json!(["email"]));
    assert_eq!(
        schema["properties"]["story"],
        json!({ "type": ["string", "null"], "maxLength": 5000, "description": "What the visitor needs." })
    );
    assert_eq!(
        schema["properties"]["email"],
        json!({ "type": "string", "format": "email" })
    );

    let changes = &document["components"]["schemas"]["IntakeChanges"];
    assert_eq!(changes["required"], json!(["step"]));
    assert_eq!(changes["properties"]["prefer"]["enum"], json!(["email", "phone", null]));
    assert_eq!(
        changes["properties"]["step"],
        json!({ "$ref": "#/components/schemas/IntakeStep" })
    );
}

#[test]
fn responses_reflect_serialization() {
    let (document, _) = document(Version::V3_1);
    let started = &document["components"]["schemas"]["StartedIntake"];

    assert_eq!(started["required"], json!(["id", "token", "createdAt"]));
    assert!(started["properties"].get("secret").is_none());
    assert_eq!(
        started["properties"]["createdAt"],
        json!({ "type": "string", "format": "date-time" })
    );

    let utm = &document["components"]["schemas"]["Utm"];
    assert_eq!(utm["required"], json!(["source"]));
    let utm_input = &document["components"]["schemas"]["UtmInput"];
    assert!(utm_input.get("required").is_none());
}

#[test]
fn operations_have_parameters_bodies_and_errors() {
    let (document, warnings) = document(Version::V3_1);
    let store = &document["paths"]["/intakes"]["post"];

    assert_eq!(store["operationId"], json!("intakesStore"));
    assert_eq!(store["summary"], json!("Start an intake."));
    assert_eq!(
        store["description"],
        json!("Returns the token that later requests send.")
    );
    assert_eq!(
        store["requestBody"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/NewIntake" })
    );
    let statuses: Vec<&String> = store["responses"].as_object().unwrap().keys().collect();
    assert_eq!(statuses, ["201", "422", "429", "500"]);

    let update = &document["paths"]["/intakes/{intake}"]["patch"];
    assert_eq!(
        update["parameters"][0]["schema"],
        json!({ "type": "string", "format": "uuid" })
    );
    let statuses: Vec<&String> = update["responses"].as_object().unwrap().keys().collect();
    assert_eq!(statuses, ["200", "401", "404", "409", "422", "500"]);
    assert_eq!(update["responses"]["409"]["description"], json!("The intake is closed"));

    let audio = &document["paths"]["/intakes/{intake}/audio"]["post"];
    let multipart = &audio["requestBody"]["content"]["multipart/form-data"]["schema"];
    assert_eq!(multipart, &json!({ "$ref": "#/components/schemas/NewAudio" }));
    assert_eq!(
        document["components"]["schemas"]["NewAudio"]["properties"]["audio"],
        json!({
            "type": "string",
            "format": "binary",
            "contentMediaType": "audio/*, video/webm",
            "x-maxKilobytes": 15360,
        })
    );

    let index = &document["paths"]["/events"]["get"];
    assert_eq!(index["tags"], json!(["events"]));
    assert_eq!(index["security"], json!([{ "bearerAuth": [] }]));
    assert_eq!(index["parameters"][0]["name"], json!("page"));
    assert_eq!(index["parameters"][0]["required"], json!(false));
    assert_eq!(index["parameters"][0]["schema"]["minimum"], json!(1));

    let event = &document["components"]["schemas"]["Event"];
    assert_eq!(
        event["oneOf"][2],
        json!({ "type": "object", "properties": { "kind": { "type": "string", "enum": ["spam"] } }, "required": ["kind"] })
    );

    assert!(document["paths"]["/plain"]["get"].is_object());
    assert!(warnings.iter().any(|warning| warning.contains("intakes.undocumented")));
}

#[test]
fn the_3_0_document_uses_nullable() {
    let (document, _) = document_3_0();

    assert_eq!(document["openapi"], json!("3.0.3"));
    assert_eq!(
        document["components"]["schemas"]["NewIntake"]["properties"]["story"],
        json!({ "type": "string", "maxLength": 5000, "description": "What the visitor needs.", "nullable": true })
    );
}
