# ADR 0001: Replace the PHP backend with Rust

- Status: accepted
- Date: 2026-12-28

## Context

Releases up to 1.1.2 ran on PHP 8 behind Apache. The backend was small and well tested, but it needed a language runtime, a web server and rewrite rules in production. Security headers were configured in two places, and the test suite mixed PHP, Python and Rust.

The browser performs all encryption, so the backend's job is narrow: validate, rate-limit, store, and hand out each single-use message once.

## Decision

Replace the backend with one Rust executable that serves the API and the static client. Keep the HTTP contract, the environment variables, the database schema and the encrypted format unchanged.

- **Axum, Tokio and hyper** handle HTTP. The accept loop is our own, because `axum::serve` offers neither a header timeout nor a connection limit.
- **SQLx with bundled SQLite** handles storage. Its query functions accept only `&'static str` unless a caller opts out explicitly, so the compiler rejects SQL built at run time. It also provides migrations and `BEGIN IMMEDIATE` transactions. `rusqlite` would have fewer dependencies, but it blocks the calling thread and has no migrations.
- **First-party `unsafe` code is forbidden** by a crate attribute and by a workspace lint.
- **The TypeScript client stays.** It had no framework and needed none.
- **Burn-after-reveal stays in the database.** A `BEGIN IMMEDIATE` transaction selects and deletes the row, so the guarantee also holds when several processes share one file.

## Consequences

- The production image contains one static executable and the built client.
- Contributors need Rust and Node.js. PHP, Composer and Python are gone.
- The first build is slow because it compiles SQLite and the dependency tree.
- Dependencies contain `unsafe` code, SQLite itself is C, and we rely on their maintainers. See [ARCHITECTURE.md](../ARCHITECTURE.md#unsafe-code).
- TLS is left to a reverse proxy, as in the reference deployment before.

## Alternatives

- **Keep PHP.** It worked, but kept the runtime, Apache and the duplicated header configuration.
- **Embed the client in the executable.** This would leave a single file to deploy, but every change to the client would require a Rust build.
