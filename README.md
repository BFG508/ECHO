<p><img src=".github/assets/social-preview.png" alt="ECHO, Ephemeral Cryptographic Handoff Online: encrypted messages that delete themselves" width="100%"></p>

# ECHO

**E**phemeral **C**ryptographic **H**andoff **O**nline

ECHO sends end-to-end encrypted messages through links that expire or open only once. The browser encrypts and decrypts. The server stores the ciphertext and never receives the key, which stays in the part of the link after the `#`.

ECHO runs as one Rust executable with SQLite, and the client is strict TypeScript without a framework. Version 2.1.1 is meant for self-hosting and small trusted deployments. It has not had an independent security audit.

| | |
|:---:|:---:|
| ![The create screen with a message, a lifetime of one day, burn after first reveal and a passphrase](brand/screenshots/create.png) | ![The link screen in dark mode, with the trace of the time left and the facts about the echo](brand/screenshots/created.png) |
| ![On a phone, the recipient is asked for the passphrase after a wrong one](brand/screenshots/passphrase-phone.png) | ![On a phone in dark mode, the decrypted message and a note that the server deleted its copy](brand/screenshots/message-phone.png) |

## What it does

| Area | Details |
|:---|:---|
| Messages | Up to 64 KiB of text in any script, shown as plain text |
| Lifetime | 5 minutes, 1 hour, 1 day or 7 days. A trace of 64 marks shows the time left, and the current one glows amber |
| Burn after first reveal | The server deletes the message in the same transaction that hands it out |
| Passphrase | Optional, given to the recipient another way. 5 wrong ones delete the message |
| Sharing | Copy the link, use the system share sheet, or show a QR code drawn in the browser |
| Privacy | No accounts, cookies, analytics, browser storage or requests to other hosts |

## How it works

1. The browser makes a random 256-bit secret and a random identifier. HKDF-SHA-256 turns the secret into an AES-256-GCM key and an access proof.
2. The browser pads the message to the next power of two and encrypts it. It sends the ciphertext and a SHA-256 hash of the access proof. The secret goes into the link after `#`, which browsers never send to the server.
3. The recipient opens the link. Nothing downloads until they select **Reveal echo**, so link previews in chat apps consume nothing.
4. The recipient's browser derives the same proof. The server compares its hash in constant time, deletes a single-use message in the same transaction, and returns the ciphertext.
5. The browser decrypts the message and shows it as text.

With a passphrase, Argon2id hashes it with 64 MiB of memory and 3 passes. The key and the access proof then depend on the passphrase as well, so someone with the link but without the passphrase cannot even download the ciphertext.

## Security

| Property | Detail |
|:---|:---|
| Encryption | AES-256-GCM with a random 96-bit IV, bound to the echo's identifier and format |
| Keys | A random 256-bit secret per message; HKDF-SHA-256 derives separate encryption and access keys |
| Passphrases | Argon2id (RFC 9106: 64 MiB, 3 passes), combined with the link secret |
| Quantum computers | No public-key cryptography to break. AES-256 keeps about 128 bits against Grover's algorithm |
| Message length | Padded to a power of two, at least 256 bytes |
| One reveal | Select and delete in one SQLite transaction. Tests race 60 clients across two server processes and require exactly one success |
| Page | Strict content security policy with Trusted Types, no inline code, no third-party hosts |
| Verifiable client | Every build lists the SHA-256 of its files. `app/scripts/verify-client.mjs` compares a live server with a local build |
| Logs | No identifiers, client addresses, ciphertext or proofs. Rate limits store an HMAC of the client address |
| Server code | Rust with `unsafe` forbidden, no `unwrap` in server code, SQL only as literals with bound parameters |

"Burned" means that the server handed out the ciphertext, not that somebody read it. The server also delivers the JavaScript that encrypts, so you have to trust whoever runs it, or check its files with `verify-client.mjs`. [SECURITY.md](SECURITY.md) has the full threat model, the formats and the reasoning about quantum computers.

## Compatibility

| Dimension | Support |
|:---|:---|
| Browsers | Chrome and Edge 85, Firefox 79, Safari 14, Samsung Internet 14, Opera 71, or later. Tests run in Chromium, Firefox and WebKit |
| Devices | Phones, tablets, laptops and desktops, from 320 pixels wide; iPhone and iPad with iOS 14 or later; Android with a current Chrome or Firefox |
| Input and display | Keyboard alone, touch and mouse; every control has a name for screen readers; light and dark themes; reduced motion |
| Server | Linux, macOS and Windows, tested in CI on all three. Any system with Rust 1.95 and a C compiler |
| Container | A Docker image of about 8 MB with no shell, for x86-64 and ARM64. CI builds and tests both on native runners |
| Links and data | Links, databases and API clients from 1.1.2 and 2.0.0 keep working. Recorded exchanges in `tests/fixtures` and fixed sample links check this |

The page asks for all its modules at once and loads Argon2id and the QR encoder only when they are needed. The server sends Brotli or gzip files made at build time.

## Quick start

```bash
docker compose up --build
```

Open `http://localhost:8080`.

1. Write a message, choose its lifetime and decide whether it burns after the first reveal. Add a passphrase if the link might pass through other hands.
2. Share the complete link. Without the part after the `#`, nobody can decrypt the message.
3. Give the passphrase another way, for example by phone.

On an ARM64 machine, `docker compose up --build` builds the ARM64 image. To build it on an x86-64 computer, run `docker buildx build --platform linux/arm64 --load -t echo .`. Docker then emulates ARM64 with QEMU, and the build took 55 minutes on a desktop.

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

ECHO speaks plain HTTP. On an untrusted network, put it behind a reverse proxy with HTTPS, such as [Caddy](deploy/caddy/Caddyfile.example). Caddy 2.10 and later also negotiates the post-quantum key exchange X25519MLKEM768. Then create a `.env` file:

```bash
echo "ECHO_RATE_LIMIT_SECRET=$(openssl rand -hex 32)" >> .env
echo "ECHO_TRUSTED_PROXIES=172.16.0.0/12" >> .env
echo "ECHO_ENABLE_HSTS=true" >> .env
```

`ECHO_TRUSTED_PROXIES` must match the address from which the server sees the proxy. With Compose and a proxy on the host, that is the gateway of the Docker network, usually within `172.16.0.0/12`. For a server that runs directly on the host, it is `127.0.0.1`. Publish port 8080 only to the proxy: with a range this wide, any client that reaches the port through the gateway is trusted too.

Expired messages are deleted when new requests arrive. For servers with little traffic, [schedule the cleanup command](deploy/cleanup/echo-cleanup.cron.example).

To upgrade from the PHP releases or to roll back, see [docs/DATABASE.md](docs/DATABASE.md).

## Build and test

Requirements: stable Rust, Node.js 22 or later, and a C compiler for SQLite (Visual Studio Build Tools on Windows, Xcode command line tools on macOS).

| Task | Linux and macOS | Windows PowerShell |
|---|---|---|
| Build | `make build` | `npm ci --prefix app; npm run build --prefix app; cargo build --release --locked --manifest-path rust/Cargo.toml` |
| Build the client and run a debug server | `make dev` | `npm run build --prefix app; cargo run --manifest-path rust/Cargo.toml` |
| Build and run the release server | `make serve` | Build, then `.\rust\target\release\echo-server.exe` |
| Test | `make test` | See [docs/TESTING.md](docs/TESTING.md#windows-without-make) |
| Browser tests | `make test-e2e` | See [docs/TESTING.md](docs/TESTING.md#windows-without-make) |
| Dependency audit | `make audit` | Runs in CI |
| Check a server's client | `node app/scripts/verify-client.mjs <URL>` | The same |
| Remove expired messages | `make cleanup-expired` | `cargo run --release --manifest-path rust/Cargo.toml -- cleanup` |

Run these from the repository root. The server listens on `127.0.0.1:8080` and stores its data in `var/echo.sqlite`.

## Project layout

```text
rust/       server, SQL migrations and dependency policy
app/        browser client in TypeScript, its build scripts and the vendored QR encoder
tests/      unit, integration, browser and security regression tests
brand/      logo, screenshots and every logo proposal
deploy/     reverse proxy and cleanup examples
docs/       architecture, database, testing and migration
submodules/skills/ writing and design guides for contributors, not needed to build
VERSION     release version, reported by /api/health
```

- [Architecture](docs/ARCHITECTURE.md), including the API and resource limits
- [Database](docs/DATABASE.md), with upgrades and rollbacks
- [Testing](docs/TESTING.md)
- [Migration from PHP](docs/MIGRATION.md) and [the decision behind it](docs/adr/0001-rust-backend.md)
- [Security model](SECURITY.md), [contributing](CONTRIBUTING.md), [changelog](CHANGELOG.md) and [roadmap](ROADMAP.md)

### Coding assistants

[AI.md](AI.md) holds the shared repository rules for coding assistants. `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` load it for each tool. `submodules/skills/` holds the writing and design guides as Git submodules; the app builds without them. Fetch them with:

```bash
git submodule update --init --depth 1
```

## License

Copyright 2026-2027 BFG508. ECHO is licensed under the [Apache License 2.0](LICENSE). You may use, modify and distribute it, also in closed products, if you keep the license and the notices and mark the files that you changed. It comes with no warranty.

### Third parties

| Component | License |
|:---|:---|
| QRCode for JavaScript, by Kazuhiko Arase | MIT |
| @noble/hashes, Argon2id in the browser | MIT |
| Atkinson Hyperlegible Next and Mono | SIL OFL 1.1 |
| Rust crates of the server | MIT, Apache-2.0 or BSD-3-Clause |
| SQLite | Public domain |

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) has the full notices.
