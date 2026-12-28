# E.C.H.O. 🔐
**E**phemeral **C**ryptographic **H**andoff **O**nline

ECHO shares end-to-end encrypted messages through links that expire or work only once. The browser encrypts and decrypts. The server stores ciphertext and never receives the key, which stays in the part of the link after the `#`.

Version 1.1.2 is a stable prototype for self-hosting and small trusted deployments. It has not had an independent security audit.

| Property | Detail |
|---|---|
| Encryption | AES-256-GCM through the browser's Web Crypto API |
| Keys | A random 256-bit secret per message; HKDF-SHA-256 derives separate encryption and access keys |
| Lifetime | 5 minutes, 1 hour, 1 day or 7 days, optionally burned after the first reveal |
| Server | One Rust executable with no first-party `unsafe` code, and SQLite |
| Client | Strict TypeScript without a framework or runtime dependencies |
| Privacy | No accounts, cookies, analytics or third-party requests |
| License | Apache-2.0 |

## Quick start

```bash
docker compose up --build
```

Open `http://localhost:8080`.

1. Write a message, choose its lifetime and decide whether it burns after the first reveal.
2. Share the complete link. Without the part after the `#`, nobody can decrypt the message.
3. The recipient selects **Reveal echo**. Opening the link alone does not consume the message, so link previews are harmless.

## What ECHO guarantees

- **One reveal.** A single-use message is selected and deleted in one SQLite transaction. Tests race 60 clients across two server processes and require exactly one success.
- **Expiry.** The server refuses expired messages and deletes them.
- **Proof before access.** Knowing a message's identifier is not enough to retrieve or destroy it. The server checks a proof that only the complete link can produce.
- **Quiet logs.** Logs contain no identifiers, client addresses, ciphertext or proofs. Rate limits store an HMAC of the client address.

"Burned" means that the server handed out the ciphertext, not that somebody read it. The server also delivers the JavaScript that encrypts, so you have to trust whoever runs it. [SECURITY.md](SECURITY.md) has the full threat model.

## Development

Requirements: stable Rust, Node.js 22 or later, and a C compiler for SQLite (Visual Studio Build Tools on Windows, Xcode command line tools on macOS).

| Task | Linux and macOS | Windows PowerShell |
|---|---|---|
| Build | `make build` | `npm ci --prefix app; npm run build --prefix app; cargo build --release --locked --manifest-path rust/Cargo.toml` |
| Build the client and run a debug server | `make dev` | `npm run build --prefix app; cargo run --manifest-path rust/Cargo.toml` |
| Build and run the release server | `make serve` | Build, then `.\rust\target\release\echo-server.exe` |
| Test | `make test` | See [docs/TESTING.md](docs/TESTING.md#windows-without-make) |
| Browser tests | `make test-e2e` | See [docs/TESTING.md](docs/TESTING.md#windows-without-make) |
| Remove expired messages | `make cleanup-expired` | `cargo run --release --manifest-path rust/Cargo.toml -- cleanup` |

Run these from the repository root. The server listens on `127.0.0.1:8080` and stores its data in `var/echo.sqlite`.

## Configuration

The server reads environment variables. [.env.example](.env.example) describes all of them.

| Variable | Default | Purpose |
|---|---|---|
| `ECHO_DSN` | `sqlite:var/echo.sqlite` | Database file |
| `ECHO_BIND_ADDR` | `127.0.0.1:8080` | Listen address |
| `ECHO_STATIC_DIR` | `app/dist` | Built client |
| `ECHO_RATE_LIMIT_SECRET` | Published placeholder | Key that pseudonymizes client addresses |
| `ECHO_TRUSTED_PROXIES` | None | Proxies whose `X-Forwarded-*` headers are used |
| `ECHO_ALLOWED_ORIGINS` | None | Additional browser origins |
| `ECHO_ENABLE_HSTS` | `false` | Send HSTS on HTTPS requests |
| `ECHO_CREATE_LIMIT`, `ECHO_REVEAL_LIMIT` | `20`, `60` | Requests per client and window |
| `ECHO_RATE_WINDOW_SECONDS` | `60` | Window length |
| `ECHO_MAX_CIPHERTEXT_CHARS` | `100000` | Largest message |
| `ECHO_MAX_CONNECTIONS` | `256` | Open connections |
| `ECHO_DB_BUSY_TIMEOUT_MS` | `5000` | Wait for the database lock |
| `ECHO_LOG_LEVEL` | `info` | `off`, `error` or `info` |
| `ECHO_APP_ENV` | `production` | Label in the startup log |

## Deployment

ECHO speaks plain HTTP. On an untrusted network, put it behind a reverse proxy with HTTPS, such as [Caddy](deploy/caddy/Caddyfile.example), and create a `.env` file:

```bash
echo "ECHO_RATE_LIMIT_SECRET=$(openssl rand -hex 32)" >> .env
echo "ECHO_TRUSTED_PROXIES=172.16.0.0/12" >> .env
echo "ECHO_ENABLE_HSTS=true" >> .env
```

`ECHO_TRUSTED_PROXIES` must match the address from which the server sees the proxy. With Compose and a proxy on the host, that is the gateway of the Docker network, usually within `172.16.0.0/12`. For a server that runs directly on the host, it is `127.0.0.1`. Publish port 8080 only to the proxy: with a range this wide, any client that reaches the port through the gateway is trusted too.

Expired messages are deleted when new requests arrive. For servers with little traffic, [schedule the cleanup command](deploy/cleanup/echo-cleanup.cron.example).

To upgrade from the PHP releases or roll back, see [docs/DATABASE.md](docs/DATABASE.md#upgrading-from-php-112-or-earlier).

## Project layout

```text
rust/       server, SQL migrations and dependency policy
app/        browser client in TypeScript
tests/      unit, integration, browser and security regression tests
deploy/     reverse proxy and cleanup examples
docs/       architecture, database, testing and migration
VERSION     release version, reported by /api/health
```

- [Architecture](docs/ARCHITECTURE.md), including the API and resource limits
- [Database](docs/DATABASE.md)
- [Testing](docs/TESTING.md)
- [Migration from PHP](docs/MIGRATION.md) and [the decision behind it](docs/adr/0001-rust-backend.md)
- [Security model](SECURITY.md), [contributing](CONTRIBUTING.md), [changelog](CHANGELOG.md) and [third-party notices](THIRD_PARTY_NOTICES.md)
