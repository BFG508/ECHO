# Changelog

## 2.1.1

The server and the encrypted format are the same as in 2.1.0. Links, databases and API clients of every earlier release keep working, and the database does not change.

### Container

- CI builds and tests the container image on a native ARM64 runner as well as on x86-64, and checks that each image has the expected architecture. The ARM64 image passes the same checks: health, cleanup, a restart that keeps echoes, a one-time echo that burns once, and a client identical to a local build.
- The README explains how to build the ARM64 image on an x86-64 computer with `docker buildx`. Under emulation the build takes close to an hour.

### Documentation

- The README and the social preview say what the name means: Ephemeral Cryptographic Handoff Online.
- The social preview has a source in `brand/social-preview`, and `render.mjs` rebuilds the PNG from it.
- ROADMAP.md lists what is verified and the three checks that need a person or a device: a screen reader pass, Argon2id on a low-end phone and a Raspberry Pi.

### Tests

- Firefox sometimes never fires `load` in a new tab. The browser tests retried only after the full timeout of 30 seconds, and in CI a WebKit test timed out while Firefox waited. The first try now waits 10 seconds, and any other step up to 60.
- When a browser test fails, it prints the page address, the text on the page and the console problems.

## 2.1.0

Links, databases and API clients of 2.0.0 and 1.1.2 keep working. The server adds two columns to the database when it starts. To go back to 2.0.0 afterwards, follow [docs/DATABASE.md](docs/DATABASE.md#rolling-back).

### Security

- An echo can have a passphrase, which the sender gives the recipient another way. The browser hashes it with Argon2id (64 MiB, 3 passes) and combines it with the key in the link. Neither the link nor the passphrase alone opens the echo or burns it.
- The server deletes an echo with a passphrase after 5 wrong ones. A wrong passphrase gets the same 404 as a missing echo.
- New links use format 2. The message is padded to the next power of two, at least 256 bytes, so the server and the network see only that size. Format 1 links still open.
- The page enforces Trusted Types, so no string can reach an HTML or script sink in browsers that support them.
- Every build lists the SHA-256 of each client file in `SHA256SUMS`. `app/scripts/verify-client.mjs` compares the files a server sends with a local build of the same release.
- [SECURITY.md](SECURITY.md) explains why the design resists quantum computers, and how to turn on post-quantum TLS in the reverse proxy.

### Speed and compatibility

- The page asks for all its modules at once, and the server sends Brotli files to browsers that accept them. Argon2id and the QR encoder load only when they are needed.
- The client runs in Chrome and Edge 85, Firefox 79 and Safari 14 or later, on desktop and mobile. Keyboard focus is now visible in browsers without `:has()`.

### Interface

- Redesigned the client. A trace shows how much of an echo's life is left, expiry is one click instead of a menu, and the texts are shorter. The page has its own fonts and still loads nothing from other hosts.
- A lost connection now gives an explanation instead of the browser's internal error text.
- The name of the burn option no longer includes its description, so screen readers can tell it apart from the message field.
- Added a logo, page icons and a social preview.
- `make` works from Git Bash on Windows.
- Added guides for AI assistants, and writing and design guides as optional submodules.

## 2.0.0

Links and databases from 1.1.2 keep working. Deployments need changes: the container listens on port 8080 instead of 80, `ECHO_DSN` accepts only `sqlite:<file>`, and the cleanup command has a new name. [docs/DATABASE.md](docs/DATABASE.md#upgrading-from-php-112-or-earlier) has the steps.

- Replaced the PHP and Apache backend with a single Rust executable. The HTTP API, environment variables, database schema and encrypted format are unchanged. [docs/MIGRATION.md](docs/MIGRATION.md) lists the small differences, and [docs/DATABASE.md](docs/DATABASE.md) explains upgrade and rollback.
- The container image no longer includes a shell or a language runtime, runs as an unprivileged user, and listens on port 8080 instead of 80.
- Expiry is checked after the database lock is acquired, so waiting requests can no longer reveal a message that has just expired.
- Identifiers and other fields that end in a newline are now rejected.
- Added limits for open connections, slow clients and shutdown, and a `healthcheck` command.
- Static files are compressed and revalidated.
- The client checks the shape of server responses and is built into `app/dist` only; generated files are no longer committed.
- Links created by 1.1.2 and its databases are covered by tests, as are reveals that race across server processes.
- Reorganized the repository into `rust/`, `app/` and `tests/`. Tests are written in Rust, and in JavaScript for the client. PHP and Python are no longer used.

## 1.1.2 — Stable Prototype

- Added blocking PER Coding Style enforcement for PHP in CI.
- Added explicit Red Team regression tests for XSS and SQL injection, including hostile payload corpora.
- Added `CONTRIBUTING.md` with coding, security, testing, and pull-request requirements.
- Refined the SQL injection regression test to allow trusted local schema execution while continuing to reject user-controlled SQL construction.
- Synchronized README, application, frontend package, health endpoint, and release version metadata at 1.1.2.
- No product or cryptographic behavior changes: this release establishes and freezes the stable prototype baseline.

## 1.1.1 — Final Prototype

- Final CI/E2E stabilization with Python Playwright pinned to the published 1.62.0 release.
- Made the encrypted-link E2E locator role-specific and exact to avoid ambiguity with the local QR canvas.
- Added a narrowly scoped Firefox navigation retry for the Playwright 1.62 navigation flake, waiting for `load` before interaction.
- Synchronized application, frontend package, health endpoint, and release version metadata at 1.1.1.
- No new product features: this release closes the prototype validation phase.

## 1.1.0 — Prototype hardening

- HMAC-SHA-256 pseudonymization for rate-limit identities.
- Explicit trusted reverse-proxy CIDR handling and forwarded HTTPS support.
- Independent expiry cleanup utility and scheduling example.
- Structured privacy-preserving operational logs.
- Reproducible npm lockfile and pinned PHP Docker image/digest.
- Read-only/hardened Docker Compose runtime defaults.
- Local QR generation, Web Share support, countdowns, copy-message flow, and clearer one-time reveal semantics.
- Expanded randomized/tamper cryptographic tests and backend fuzz checks.
- 50-process one-time reveal concurrency test.
- Cross-browser Playwright E2E and accessibility smoke suite.
- Expanded security model, backup policy, proxy guidance, and manual accessibility checklist.

## 1.0.0 — Functional prototype

- Browser-side AES-256-GCM encryption and HKDF-SHA-256 key separation.
- PHP/SQLite backend with expiring and one-time encrypted messages.
- Basic security headers, validation, rate limiting, Docker deployment, CI, and documentation.

## 0.0.0 — Skeleton

- Initial repository/file structure without implementation.
