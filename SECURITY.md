# Security Policy

## Supported versions

Only the latest release, and the `main` branch, receive security fixes.

## Reporting a vulnerability

Please don't report security vulnerabilities in public issues, discussions, or pull requests.

Report them privately through [GitHub's private vulnerability reporting](https://github.com/ivanfuhr/laravel-rust-typegen/security/advisories/new). Include what you found, how to reproduce it, and the impact you expect.

You can expect an acknowledgement within a few days. Once a fix is ready, it ships in a release and the advisory is published, crediting you unless you'd rather stay anonymous.

## Scope

laravel-rust-typegen runs at development time: it reads your application's routes and types and writes TypeScript. Issues that matter most include:

- Generated code that could execute something unintended in the browser, such as unescaped strings from route patterns or schema values.
- The `typegen:generate` command writing or deleting files outside its output folder.
- The local server's automatic regeneration running anything other than the application's own `typegen:generate`.
