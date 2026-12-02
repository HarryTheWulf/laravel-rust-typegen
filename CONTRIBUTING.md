# Contributing

Thanks for helping improve laravel-rust-typegen! Bug reports, ideas, and pull requests are all welcome.

## Before you start

- **Bugs:** open an [issue](https://github.com/ivanfuhr/laravel-rust-typegen/issues/new/choose) with the Rust involved and the TypeScript you got. A minimal reproduction makes a fix much faster.
- **Features:** open an issue first for anything bigger than a small fix, so we can agree on the approach before you spend time on it. Some ideas fit best as a custom `Generator` in your own application.
- **Security issues:** never open a public issue. Follow [SECURITY.md](SECURITY.md).

## Setup

You need a Rust toolchain matching `rust-version` in [Cargo.toml](Cargo.toml). The TypeScript checks also need Node 22.18 or newer, with nothing to install: `npx` fetches the pinned TypeScript.

```shell
git clone https://github.com/ivanfuhr/laravel-rust-typegen.git
cd laravel-rust-typegen
```

## Layout

| Path | What lives there |
| --- | --- |
| `crates/typegen/src/manifest.rs` | Collects routes, pages, events, channels, and schemas from the application |
| `crates/typegen/src/typescript/` | `Code` (indenting writer), `Type` (printable type tree), the JSON Schema converter, and `validate` |
| `crates/typegen/src/generate/` | `Typegen`, the `Generator` trait, and the built-in generators; `runtime.ts` is copied into the output as is |
| `crates/typegen/src/command.rs` | The `typegen:generate` command |
| `crates/typegen-macros/` | The derive macros |
| `test/` | Checks of the TypeScript `crates/typegen/tests/generate.rs` writes: `types.ts` with strict `tsc`, `generated.test.ts` in Node |

## Making changes

- Build generated code with `Code` and `Type` rather than concatenating strings, so indentation stays right.
- Every generated file must parse; `Typegen::generate` rejects ones that don't.
- Add a Rust test for what the generator writes, and extend the fixture in `crates/typegen/tests/generate.rs`, plus `test/types.ts` or `test/generated.test.ts` when the change affects types or runtime behavior.
- Keep comments for the *why*, and update the README and CHANGELOG when users will notice the change.

## Checks

Run what CI runs before opening a pull request:

```shell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npx --yes --package typescript@7.0.2 -- tsc -p test/tsconfig.json
node --test test/*.test.ts
```

`cargo test` writes the fixture in `test/generated` that the last two commands check.

## Pull requests

- Branch from `main` and keep each pull request focused on one change.
- Write commit messages in the imperative mood, such as "Add enum constants".
- CI must pass, and a maintainer reviews every pull request before it is merged.

## Releasing

Maintainers bump the version in `Cargo.toml`, move the `Unreleased` notes in CHANGELOG.md under the new version, merge that, then push a `vX.Y.Z` tag. The Release workflow tests the tag and publishes both crates through trusted publishing.

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
