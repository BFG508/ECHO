# Testing

Requirements: stable Rust, Node.js 22 or later, and a C compiler for SQLite.

| Command | What it runs |
|---|---|
| `make test` | Everything except the browser tests |
| `make lint` | Formatting, Clippy and TypeScript checks |
| `make test-unit` | Server logic and client cryptography |
| `make test-integration` | HTTP, SQLite and the compiled executable |
| `make test-race` | Only the concurrency tests |
| `make test-regression` | Injection, script execution and unsafe-code checks |
| `make test-e2e` | Chromium, Firefox and WebKit |
| `make audit` | Vulnerabilities, licenses, duplicate and unused dependencies |

`cargo test --workspace --locked --manifest-path rust/Cargo.toml` runs all Rust tests, including the browser tests.

## Browser tests

Install Playwright and its browsers once:

```bash
npm ci --prefix tests/e2e
node tests/e2e/node_modules/playwright/cli.js install chromium firefox webkit
make test-e2e
```

Each test starts the real server with its own temporary database and port. `driver.mjs` only passes commands to Playwright; the assertions are in Rust. If the client build or a browser is missing, the tests fail and say what to install. They are never skipped.

## Compatibility tests

- `tests/fixtures` holds requests recorded against the PHP backend of 1.1.2 and its database schema.
- `tests/unit/crypto.test.mjs` opens fixed links made by the 1.1.2 and 2.1.0 clients, with and without a passphrase, and checks the copy of Argon2id that the browser receives against RFC 9106.
- An integration test follows the steps in [DATABASE.md](DATABASE.md#rolling-back) to go back to 2.0.0 and forward again.

## Verifying a deployed client

After `npm run build --prefix app`, this compares every file that a server sends with the local build and exits with status 1 if one differs:

```bash
node app/scripts/verify-client.mjs https://echo.example.com
```

CI runs it against the container image, and checks that Ubuntu, Windows and macOS build identical files.

## Concurrency tests

- 64 tasks on two connection pools compete for one message, 20 times.
- 60 clients of two server processes that share a database file compete for one message, 5 times.
- 60 simultaneous requests check rate-limit counters, duplicate identifiers and read counts.
- 8 connections open a new database at the same moment.

Exactly one contender may win each reveal.

## Windows without make

```powershell
npm ci --prefix app; npm test --prefix app
cargo fmt --all --manifest-path rust/Cargo.toml -- --check
cargo clippy --workspace --all-targets --all-features --locked --manifest-path rust/Cargo.toml -- -D warnings
cargo test --locked --manifest-path rust/Cargo.toml --test unit --test integration --test regression
cargo test --locked --manifest-path rust/Cargo.toml --test integration race_
cargo test --locked --manifest-path rust/Cargo.toml --test e2e -- --test-threads=4
```

The MSYS2 `make` works from PowerShell and from Git Bash. Git Bash does not pass environment variables on to it, so set `ECHO_*` variables in PowerShell when you use `make serve` or `make dev`.

## Unsafe-code audit

`cargo-geiger` is slow and exits with an error whenever it prints warnings, so it is not part of `make audit`:

```bash
cargo install --locked cargo-geiger
cd rust && cargo geiger --locked
```

## Manual accessibility pass

Before a release, check at least:

1. Keyboard-only navigation through create, share, reveal, copy and QR disclosure flows.
2. Visible focus on every interactive control.
3. Screen-reader labels for message, expiry, burn policy, share URL, reveal and QR canvas.
4. Status and error announcements after create, copy and reveal failures.
5. Light and dark mode contrast.
6. 200% browser zoom and a narrow mobile viewport.
7. One manual pass with NVDA/Firefox or VoiceOver/Safari when those platforms are available.

The automated smoke test does not replace testing with real assistive technology.
