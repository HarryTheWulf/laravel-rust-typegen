# laravel-rust-typegen

Typed routes and Inertia page props for [Laravel for Rust](https://laravel.com/rust) frontends, generated with [Kubb](https://kubb.dev).

Write your props once, in Rust, and stop repeating them as TypeScript interfaces:

```tsx
import type { PageProps } from '@/generated/pages';
import { users } from '@/generated/routes';

export default function Show({ user }: PageProps<'users/Show'>) {
    return <Link href={users.edit({ user: user.id })}>Edit</Link>;
}
```

| Package | Registry name | Role |
| --- | --- | --- |
| [`crates/typegen`](crates/typegen) | `laravel-rust-typegen` | `#[derive(Page)]`, `#[derive(SharedProps)]`, `#[derive(Export)]`, `#[derive(BroadcastEvent)]`, `typegen::channels!` and the `typegen:generate` command, which writes a JSON manifest of routes and props |
| [`crates/typegen-macros`](crates/typegen-macros) | `laravel-rust-typegen-macros` | The derive macros |
| [repository root](src) | `kubb-adapter-laravel-rust` | `adapterLaravelRust()` turns the manifest into Kubb's AST, `pluginLaravelRust()` writes route functions and the page map, `typegen()` regenerates from Vite |

The adapter describes the manifest as OpenAPI 3.1 and hands it to `@kubb/adapter-oas`, so `@kubb/plugin-ts` writes the props types and any other Kubb plugin, such as `@kubb/plugin-zod`, works on them too.

## Installation

```shell
cargo add laravel-rust-typegen --git https://github.com/ivanfuhr/laravel-rust-typegen
cargo add schemars
npm install -D github:ivanfuhr/laravel-rust-typegen kubb @kubb/plugin-ts @kubb/adapter-oas
```

Register the service provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(typegen::TypegenServiceProvider);
    })
```

## Rust

Derive `Page` on a page's props. The component defaults to the struct name without a `Props` or `Page` suffix; name it with `#[page("users/Show")]`. `typegen::render` renders the component the type belongs to:

```rust
use schemars::JsonSchema;
use serde::Serialize;

#[derive(Serialize, JsonSchema, typegen::Page)]
#[serde(rename_all = "camelCase")]
pub struct WelcomeProps {
    pub laravel_version: &'static str,
}

pub async fn show() -> Page {
    typegen::render(WelcomeProps { laravel_version: laravel::VERSION })
}
```

Derive `SharedProps` on the props your `HandleInertiaRequests` middleware shares, and return them with `IntoProps`:

```rust
#[derive(Serialize, JsonSchema, typegen::SharedProps)]
pub struct SharedProps {
    pub name: String,
}

async fn share(&self, _: &Request) -> laravel::Result<Props> {
    Ok(SharedProps { name: laravel::config().app.name.clone() }.into_props()?)
}
```

Derive `Export` on any other type the frontend needs, such as a form's request body or an enum.

### Broadcasting

Derive `BroadcastEvent` next to `Event` to export a broadcast event's payload under the name Echo listens for. It reads the same `#[event]` options, so the payload is the event's `pub` fields, without `#[event(skip)]` ones, keyed by `#[event(rename)]`:

```rust
#[derive(Event, typegen::BroadcastEvent)]
#[event(broadcast(private = "orders.{order_id}"))]
pub struct OrderShipped {
    pub order_id: i64,
    pub tracking_number: String,
}
```

Field types need `JsonSchema`. To export the channel patterns, register the function `src/app.rs` passes to `routing.channels`:

```rust
// src/routes/channels.rs
pub fn routes(channel: &mut Channels) {
    channel.private("orders.{order}", async || true);
}

typegen::channels!(routes);
```

Then write the manifest:

```shell
laravel typegen:generate
```

Every handler under `app::http::handlers::` becomes a route named after its module path, so `app::http::handlers::users::show` is `users.show`. Closures are left out.

### Route model binding

A route parameter also takes a model, read by the field route model binding finds it by. `{post:slug}` reads `slug`. Otherwise, register your models so each parameter reads its model's `route_key`, matched the way binding matches them, `{blog_post}` for `BlogPost`:

```rust
typegen::models!(User, Post);
```

Parameters of unregistered models read `id`.

### Configuration

| Environment variable | `--option` | Default |
| --- | --- | --- |
| `TYPEGEN_MANIFEST` | `--path` | `storage/typegen/manifest.json` |
| `TYPEGEN_HANDLERS` | `--handlers` | `app::http::handlers::` |

`TypegenConfig` is a regular config section, so you can also change it from `with_config` in `src/app.rs`.

## Frontend

```ts
// kubb.config.ts
import { pluginTs } from '@kubb/plugin-ts';
import { defineConfig } from 'kubb';
import { adapterLaravelRust, pluginLaravelRust } from 'kubb-adapter-laravel-rust';

export default defineConfig({
    input: './storage/typegen/manifest.json',
    output: { path: './resources/js/generated', clean: true },
    adapter: adapterLaravelRust(),
    plugins: [pluginTs(), pluginLaravelRust()],
});
```

```ts
// vite.config.ts
import { typegen } from 'kubb-adapter-laravel-rust/vite';

plugins: [typegen(), inertia(), react()];
```

`typegen()` runs `cargo run --quiet -- typegen:generate` and `npx kubb generate` when Vite starts, and again whenever a `.rs` file changes during `vite dev`.

### Routes

Every route is a function returning `{ url, method }`, which `<Link>`, `<Form>`, `router.visit` and `useForm().submit` accept:

```ts
users.show({ user: 1 }); // { url: '/users/1', method: 'get' }
users.show.url({ user: 1 }, { query: { tab: 'posts' } }); // '/users/1?tab=posts'
users.update.put({ user: 1 }); // { url: '/users/1', method: 'put' }
users.show.definition; // { methods: ['get', 'head'], url: '/users/{user}' }
```

Pass a model instead of its key, and the function reads the key the route binds it by:

```ts
users.show({ user }); // '/users/1', from user.id
blog.show({ post }); // '/blog/hello-world', from post.slug for `/blog/{post:slug}`
```

Optional (`{page?}`) and wildcard (`{*path}`) parameters are supported. A route with a domain takes the domain's parameters too and returns a protocol-relative URL:

```ts
teams.show.url({ account: 'acme', team: 3 }); // '//acme.example.com/teams/3'
```
 Handlers named like a JavaScript keyword get a trailing underscore, such as `delete_`.

### Pages

`pages.ts` maps each component to its props and augments `InertiaConfig.sharedPageProps`, so `usePage().props` knows the shared props:

```ts
import type { PageName, PageProps, Pages, SharedProps } from '@/generated/pages';
```

### Enums

`enums.ts` has a constant and a type for every schema that is a set of strings, as a unit enum serializes. Keys are the values in PascalCase:

```ts
import { PostStatus } from '@/generated/enums';

post.status === PostStatus.InReview; // 'in_review'
```

### Broadcasting

`broadcast.ts` types events and channels, and augments the global `Events` interface `@laravel/echo-react` and `@laravel/echo-vue` read, so `useEcho` knows each payload:

```ts
import { channels, events } from '@/generated/broadcast';

useEcho(channels.orders(order.id), events.OrderShipped, (event) => {
    event.tracking_number; // string
});
```

Channels nest on their dots, with a function at each parameter: `users.{user}.notifications` is `channels.users(id).notifications`. A name with dots, such as `order.shipped`, is listened for as `.order.shipped`, as Echo expects with `namespace: false`.

### Options

```ts
pluginLaravelRust({
    output: { path: '.' }, // folder for everything below, relative to the config's output.path
    routes: {
        path: 'routes',
        name: (route) => route.name.split('.'), // module path + handler name
    }, // or false
    pages: { path: 'pages.ts', augmentInertia: true }, // or false
    enums: { path: 'enums.ts' }, // or false
    broadcast: { path: 'broadcast.ts', augmentEcho: true }, // or false
    runtime: { path: 'runtime.ts' },
    importExtension: '', // '.js' for nodenext, '.ts' for Node's type stripping
    banner: '/** Generated. */\n',
});

adapterLaravelRust({ oas: {} }); // options for @kubb/adapter-oas

typegen({
    command: 'cargo run --quiet -- typegen:generate', // or false to only run Kubb, such as in CI
    kubb: 'npx kubb generate',
    patterns: ['src/**/*.rs'],
    delay: 300,
});
```

## Notes

- Props are described as they serialize, so an `Option<T>` field is always present, typed `T | null`.
- Generic types can't be derived: each derive registers one concrete schema.
- `@kubb/plugin-ts` also writes its own constant for a plain `enum` schema, such as `postStatus` with the raw values as keys. Its `enumType` option changes or drops it.
- `typegen::channels!` reads channel patterns from `Channels`' `Debug` output, the only place the framework lists them.
- Kubb skips generation when the manifest hasn't changed since the last run (`kubb-lock.json`). Pass `--force` to regenerate anyway.

## Development

```shell
cargo test
npm install && npm test
```

## License

MIT
