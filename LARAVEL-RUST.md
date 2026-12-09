# Upstream pull request descriptions

These fix branches start at `v0.2.0`. Copy the Markdown below for the branch under review.

## `laravel-rust-02`

```markdown
## Summary

`laravel-rust` dependency: `0.1` → `0.2`. Add a regression test that generates a page type from a Laravel Rust application, and update the README.

## Motivation

The [Laravel PHP 13.x Inertia guide](https://laravel.com/php/docs/13.x/frontend#inertia) shows routes and controllers returning Inertia pages to the frontend, but PHP has no precedent for this Rust dependency update. The generator must use the same Laravel Rust version as its host application so the provider and page types are compatible.

## Evidence

- **Before:** Install typegen with a Laravel Rust `0.2` app → the provider and app use different framework versions.
  **After:** `it_generates_types_from_a_laravel_application` passes: discover a route and generate its page map using Laravel Rust `0.2`.

## Merge Danger

**Door:** two-way

**Blast Radius:** Compatibility

Applications on Laravel Rust `0.1` need the earlier typegen version.

## Test plan

* [x] Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
* [x] Check generated fixture types with strict `tsc` and run `node --test test/*.test.ts`.
* [x] Verify the README records the new compatibility requirement.
```
