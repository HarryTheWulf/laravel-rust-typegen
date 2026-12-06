# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `laravel-rust-openapi` and `laravel-rust-openapi-macros`: a separate package that writes an OpenAPI 3.1 (or 3.0) document from the application's routes, `#[derive(openapi::Schema)]` types, `#[validate(..)]` rules, and `#[openapi::operation]` handlers, with the `openapi:generate` command.

## [0.2.0] - 2026-12-02

### Added

- The server regenerates the TypeScript in the background when it starts in the `local` environment. `TYPEGEN_AUTO=false` turns it off.

### Removed

- The `laravel-rust-typegen` npm package and its Vite plugin. Remove it from `package.json` and `vite.config.ts`; the server now keeps the types current, and a build runs `typegen:generate` before `vite build`.

## [0.1.0] - 2026-12-02

### Added

- `#[derive(Page)]`, `#[derive(SharedProps)]`, and `#[derive(Export)]` export Inertia page props and other types.
- `typegen:generate` writes TypeScript types, route functions, the Inertia page map, enum constants, and broadcast events and channels, with `--check` for CI.
- Route functions accept models in place of keys, read by `{post:slug}` or the `route_key` of models registered with `typegen::models!`.
- Routes with a domain build protocol-relative URLs.
- `#[derive(BroadcastEvent)]` and `typegen::channels!` export broadcast payloads and channels, and augment Laravel Echo's `Events`.
- `Typegen` configures the built-in generators, and the `Generator` trait adds your own.
- Every generated file is parsed before it is written.
- The `laravel-rust-typegen` npm package's Vite plugin regenerates when Rust files change.

[Unreleased]: https://github.com/ivanfuhr/laravel-rust-typegen/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/ivanfuhr/laravel-rust-typegen/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ivanfuhr/laravel-rust-typegen/releases/tag/v0.1.0
