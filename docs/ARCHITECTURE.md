# Architecture

ECHO is a browser client that encrypts messages, and a server that stores the ciphertext until it is revealed or expires.

```text
rust/                 server
  migrations/         SQL migrations, embedded in the executable
  src/
    main.rs           commands: serve, cleanup, healthcheck
    config.rs         environment variables
    server.rs         connections, timeouts, graceful shutdown
    app.rs            routes, request policy, security headers
    models.rs         payloads and validation
    store.rs          SQLite: echoes, rate limits, migrations
    origin.rs         origin parsing
    proxy.rs          trusted proxies and client identity
    error.rs          API errors
app/                  browser client in TypeScript
  src/crypto/         AES-256-GCM, HKDF and base64url through Web Crypto
  src/api/  src/ui/   HTTP client; views, QR code, countdown
  public/             HTML and CSS
  scripts/            build steps
  vendor/QRCode/      QR encoder
  dist/               build output (not in Git)
tests/
  unit/               pure logic of the server and the client
  integration/        HTTP, SQLite and the compiled executable
  e2e/                Chromium, Firefox and WebKit
  red_team/           injection, script execution and unsafe-code regressions
  fixtures/           behavior recorded from the PHP release
deploy/               reverse proxy and cron examples
```

## Life of a message

1. The browser generates an identifier and a 256-bit master secret, derives an encryption key and an access proof from it, and encrypts the message.
2. `POST /api/echoes` sends the ciphertext and the SHA-256 of the access proof. The secret goes into the fragment of the share link, which browsers do not send.
3. The recipient's browser derives the same proof and sends it to `POST /api/echoes/{id}/reveal`.
4. In one transaction the server deletes expired rows, compares the proof's hash in constant time, and deletes the row if it is single-use. It responds after the commit.
5. The browser decrypts the ciphertext and renders the message as text.

## Request handling

Each request passes these steps in order. Clients can observe the order, so it is part of the contract.

1. Body size and time limits
2. Static files, for `GET` and `HEAD` outside `/api`
3. `Origin` check
4. CORS preflight
5. Rate limit, which also counts requests that later turn out to be invalid
6. Validation
7. Database transaction

Security headers are added to every response in one place, `guard` in `app.rs`.

## HTTP API

| Request | Success | Errors |
|---|---|---|
| `GET /api/health` | 200 | |
| `POST /api/echoes` | 201 | 400, 409, 415, 429 |
| `POST /api/echoes/{id}/reveal` | 200 | 400, 404, 415, 429 |

Any request can also return 403 (origin), 404 (route), 408 or 413 (body), or 500. Errors have the form `{"error":{"code":"…","message":"…"}}`. A missing, expired, consumed or wrongly authorized echo always gives the same 404.

## Resource limits

| Resource | Limit |
|---|---|
| Open connections | `ECHO_MAX_CONNECTIONS`, 256 by default |
| Request head and idle keep-alive | 10 seconds |
| Request body | `ECHO_MAX_CIPHERTEXT_CHARS` + 8 KiB, within 30 seconds |
| Wait for the database lock | `ECHO_DB_BUSY_TIMEOUT_MS`, 5 seconds by default |
| Shutdown | 8 seconds for active requests |

There is no overall timeout for a handler. Cancelling one could discard a response after its message was deleted. Database work is bounded by the lock timeout instead.

The server does not limit how slowly a client reads a response. Put a reverse proxy in front of any public deployment.

## Unsafe code

`unsafe_code = "forbid"` applies to all first-party Rust, including tests, and a regression test checks that it stays in place.

Dependencies are a different matter. On 2026-12-28, `cargo-geiger` 0.14.0 found `unsafe` code in use in 80 of the 145 crates it analyzed. The largest users:

| Crates | Purpose |
|---|---|
| `tokio`, `mio`, `socket2` | Task scheduling and operating-system I/O |
| `sqlx-sqlite`, `libsqlite3-sys` | Calls into SQLite, which is written in C |
| `bytes`, `hashbrown`, `smallvec`, `memchr` | Buffers, hash tables and vectorized search |
| `parking_lot`, `futures-util`, `crossbeam-queue` | Synchronization |
| `hyper`, `httparse`, `http` | HTTP parsing |

No replacement avoids this: every Rust async runtime and SQLite binding needs it. The parts that decide who may read a message (validation, authorization and transactions) are first-party safe code.
