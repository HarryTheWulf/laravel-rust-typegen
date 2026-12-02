use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::json;
use typegen::generate::{Context, Generator, Pages, Routes};
use typegen::typescript::Code;
use typegen::{Channel, Manifest, Parameter, Route, Typegen};

fn parameter(name: &str) -> Parameter {
    Parameter {
        name: name.into(),
        optional: false,
        wildcard: false,
        key: None,
    }
}

fn route(name: &str, method: &str, uri: &str, parameters: Vec<Parameter>) -> Route {
    Route {
        name: name.into(),
        handler: format!("app::http::handlers::{}", name.replace('.', "::")),
        methods: vec![method.into()],
        uri: uri.into(),
        domain: None,
        parameters,
    }
}

/// The manifest whose TypeScript the checks in `test/` run against.
fn manifest() -> Manifest {
    let schemas = json!({
        "UserProps": { "type": "object", "properties": { "user": { "$ref": "#/$defs/User" } }, "required": ["user"] },
        "User": {
            "description": "A registered user.",
            "type": "object",
            "properties": {
                "id": { "type": "integer", "format": "uint64" },
                "email": { "type": ["string", "null"] },
                "status": { "$ref": "#/$defs/PostStatus" },
            },
            "required": ["id", "email", "status"],
        },
        "SharedProps": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] },
        "PostStatus": { "type": "string", "enum": ["draft", "in_review", "published"] },
        "Priority": { "oneOf": [{ "const": "low", "description": "Whenever." }, { "const": "high" }] },
        "OrderShipped": {
            "type": "object",
            "properties": { "order_id": { "type": "integer" }, "status": { "$ref": "#/$defs/PostStatus" } },
            "required": ["order_id", "status"],
        },
        "OrderCancelled": { "type": "object", "properties": {}, "required": [] },
    });

    Manifest {
        version: Manifest::VERSION,
        routes: vec![
            route("users.show", "GET", "/users/{user}", vec![parameter("user")]),
            route("users.update", "PUT", "/users/{user}", vec![parameter("user")]),
            route(
                "users.posts.index",
                "GET",
                "/users/{user}/posts/{page?}",
                vec![
                    parameter("user"),
                    Parameter {
                        optional: true,
                        ..parameter("page")
                    },
                ],
            ),
            route(
                "files.show",
                "GET",
                "/files/{*path}",
                vec![Parameter {
                    wildcard: true,
                    ..parameter("path")
                }],
            ),
            route("posts.delete", "DELETE", "/posts/{post}", vec![parameter("post")]),
            route(
                "blog.show",
                "GET",
                "/blog/{post:slug}",
                vec![Parameter {
                    key: Some("slug".into()),
                    ..parameter("post")
                }],
            ),
            Route {
                domain: Some("{account}.example.com".into()),
                ..route(
                    "teams.show",
                    "GET",
                    "/teams/{team}",
                    vec![parameter("account"), parameter("team")],
                )
            },
            route("home", "GET", "/", vec![]),
        ],
        pages: BTreeMap::from([("users/Show".into(), "UserProps".into())]),
        shared: Some("SharedProps".into()),
        events: BTreeMap::from([
            ("OrderShipped".into(), "OrderShipped".into()),
            ("order.cancelled".into(), "OrderCancelled".into()),
        ]),
        channels: vec![
            channel("example-channel", &[]),
            channel("orders.{order}", &["order"]),
            channel("users.{user}.notifications", &["user"]),
            channel("rooms.{room}", &["room"]),
            channel("orders", &[]),
        ],
        schemas: schemas.as_object().unwrap().clone(),
    }
}

fn channel(pattern: &str, parameters: &[&str]) -> Channel {
    Channel {
        pattern: pattern.into(),
        kind: "private".into(),
        parameters: parameters.iter().map(|parameter| (*parameter).to_owned()).collect(),
    }
}

fn file<'a>(output: &'a typegen::generate::Output, path: &str) -> &'a str {
    &output
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("`{path}` wasn't generated"))
        .source
}

#[test]
fn it_writes_the_fixture_the_typescript_checks_use() {
    let output = Typegen::new().import_extension(".ts").generate(&manifest()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/generated");

    let _ = std::fs::remove_dir_all(&root);
    for generated in &output.files {
        let path = root.join(&generated.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &generated.source).unwrap();
    }

    assert_eq!(
        output.warnings,
        ["Left out the channel `orders`: its segments clash with another channel's."]
    );
}

#[test]
fn types_are_indented_and_documented() {
    let output = Typegen::new().generate(&manifest()).unwrap();

    assert!(file(&output, "types.ts").contains(
        "/** A registered user. */\nexport type User = {\n  id: number\n  email: string | null\n  status: PostStatus\n}\n"
    ));
}

#[test]
fn pages_import_schema_types_around_their_own_names() {
    let output = Typegen::new().generate(&manifest()).unwrap();
    let pages = file(&output, "pages.ts");

    assert!(pages.contains("import type { SharedProps as SharedPropsSchema, UserProps } from './types'"));
    assert!(pages.contains("export type Pages = {\n  'users/Show': UserProps\n}"));
    assert!(pages.contains("declare module '@inertiajs/core' {\n  export interface InertiaConfig {\n    sharedPageProps: SharedProps\n  }\n}"));
}

#[test]
fn generators_can_be_configured_replaced_and_added() {
    struct Version;

    impl Generator for Version {
        fn name(&self) -> &str {
            "version"
        }

        fn generate(&self, context: &mut Context<'_>) {
            let mut code = Code::new();
            code.line(format!("export const routes = {}", context.manifest().routes.len()));
            context.emit("version.ts", code);
        }
    }

    let output = Typegen::empty()
        .with(
            Routes::new()
                .path("api")
                .runtime("lib/url.ts")
                .namer(|route| vec!["actions".into(), route.name.replace('.', "_")]),
        )
        .with(Pages::new().augment_inertia(false))
        .with(Version)
        .banner("// custom")
        .generate(&manifest())
        .unwrap();

    let paths: Vec<&str> = output.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "types.ts",
            "lib/url.ts",
            "api/actions.ts",
            "api/index.ts",
            "pages.ts",
            "version.ts"
        ]
    );

    let actions = file(&output, "api/actions.ts");
    assert!(actions.starts_with("// custom\n\n"));
    assert!(actions.contains("from '../lib/url'"));
    assert!(actions.contains("export const users_posts_index = Object.assign("));
    assert!(!file(&output, "pages.ts").contains("declare module"));
    assert_eq!(file(&output, "version.ts"), "// custom\n\nexport const routes = 8\n");

    let without = Typegen::new().without(Pages::NAME).generate(&manifest()).unwrap();
    assert!(without.files.iter().all(|file| file.path != "pages.ts"));
}

#[test]
fn invalid_output_is_rejected_with_its_location() {
    struct Broken;

    impl Generator for Broken {
        fn name(&self) -> &str {
            "broken"
        }

        fn generate(&self, context: &mut Context<'_>) {
            let mut code = Code::new();
            code.line("export const = 1");
            context.emit("broken.ts", code);
        }
    }

    let error = Typegen::empty().with(Broken).generate(&manifest()).unwrap_err();

    assert_eq!(error.errors.len(), 1);
    assert_eq!(error.errors[0].0, "broken.ts");
    assert!(error.to_string().contains("broken.ts:6:"));
}
