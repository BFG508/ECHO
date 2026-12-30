# ECHO security model

ECHO is a prototype designed so that plaintext, the master secret, and derived decryption keys are processed in the browser rather than stored by the server. It has not undergone an independent security audit and should not be treated as a high-assurance system for critical secrets.

## Cryptographic design

- Every echo receives a random 256-bit master secret and a random 128-bit identifier from `crypto.getRandomValues`.
- HKDF-SHA-256 uses the identifier as salt and separate labels to derive an AES-256-GCM key and an access proof. Format 2 labels are `ECHO:encryption:v2:<mode>` and `ECHO:access:v2:<mode>`, where the mode is `p` with a passphrase and `n` without one. Format 1 used `ECHO:encryption:v1` and `ECHO:access:v1`.
- AES-256-GCM uses a fresh random 96-bit IV and a 128-bit tag. It authenticates `ECHO:v2:<mode>:<id>` as additional data, or `ECHO:v1:<id>` in format 1, so a ciphertext cannot be moved to another echo, format or mode.
- Before encryption, format 2 pads the message with zero bytes to the next power of two, at least 256 bytes. Observers learn that size, not the exact length.
- The share link carries the identifier, the master secret and the format after `#`: `#/open/<id>.<secret>` in format 1, followed by `.2` or `.2p` in format 2. Browsers do not send the part after `#` in HTTP requests, and ECHO sends `Referrer-Policy: no-referrer`.
- The server stores the ciphertext, the IV, the expiry, the burn policy, the identifier, the limit of wrong passphrases if there is one, and only a SHA-256 hash of the access proof.
- A wrong key derives the wrong access proof. Knowing the identifier alone is not enough to read or burn an echo.

## Passphrases

A sender can add a passphrase of at least 8 characters, to give to the recipient another way, for example by phone. Then the link alone is not enough.

- The browser normalizes the passphrase to Unicode NFC and hashes it with Argon2id: 64 MiB of memory, 3 passes, 1 lane and a 32-byte output, the second recommendation of RFC 9106. The salt is `ECHO:passphrase:v2:` followed by the identifier.
- HKDF receives the master secret and the Argon2id output together. Both the encryption key and the access proof depend on both, so someone with the link but without the passphrase cannot download the ciphertext.
- Such a person can only guess online. The server deletes the echo after 5 wrong access proofs, and the rate limit slows the guesses. The limit is stored in plain form, so the server knows which echoes have a passphrase.
- Somebody with the link and a copy of the database could guess offline. Argon2id makes each guess cost 64 MiB and about a second, so a long passphrase matters.
- Argon2id runs in JavaScript from [@noble/hashes](https://github.com/paulmillr/noble-hashes) 2.5.1. The library was audited by Cure53 at version 1.0.0, before it had Argon2. A unit test checks the copy that the browser receives against the test vector of RFC 9106.

## Quantum computers

ECHO uses no public-key cryptography, which is the part that a quantum computer breaks with Shor's algorithm. Every key is a random 256-bit secret that travels inside the link.

- Grover's algorithm halves the effective strength of a symmetric key. AES-256 keeps about 128 bits against a quantum computer, the strongest category of NIST's post-quantum levels.
- SHA-256, HMAC-SHA-256, HKDF-SHA-256 and Argon2id keep at least 128 bits of preimage resistance against Grover's algorithm.
- The remaining risk is the channel that carries the link, and TLS between the browser and the server. Use a messenger with post-quantum key exchange for the link, and see [HTTPS](#https-and-server-delivered-javascript) for TLS.

## Burn-after-reveal semantics

The user-facing option is deliberately described as **Burn after first reveal**. A one-time echo is selected and deleted inside one SQLite `BEGIN IMMEDIATE` transaction after successful authorization.

This guarantees the live database cannot successfully return the same one-time payload twice under normal concurrent access. Race tests with 60 or more contenders, on separate connection pools and in separate server processes, require exactly one successful reveal.

“Burned” does **not** mean ECHO can prove a human saw the plaintext. A network interruption, tab closure, browser crash, or decryption failure after authorized retrieval can leave the encrypted server copy consumed before the recipient actually reads it. ECHO intentionally prefers this simple one-shot semantic over a more complex two-phase acknowledgement protocol in the prototype.

SQLite `secure_delete` is enabled as defense in depth, but deletion is still an application-level guarantee rather than a promise of forensic erasure. WAL files, snapshots, storage layers, backups, or host-level copies may retain encrypted bytes. After a power failure, SQLite may also lose its most recent commits, so a message burned moments earlier could become available again; see [docs/DATABASE.md](docs/DATABASE.md#is-wal-suitable).

## Rate-limit privacy

The rate limiter does not store raw client IP addresses or plain `SHA256(IP)` values. It stores:

```text
HMAC-SHA-256(ECHO_RATE_LIMIT_SECRET, client_ip)
```

A unique, private server secret is required for this to protect against offline enumeration of the IPv4 space. The Docker Compose fallback exists only to make local prototype startup easy and **must be replaced before public deployment**. The server logs a warning at startup when it runs with a published value.

Generate one with:

```bash
openssl rand -hex 32
```

Changing this secret invalidates existing rate-limit buckets but does not affect encrypted echoes.

## Trusted reverse proxies

Forwarded headers are ignored by default. `X-Forwarded-For`, `X-Forwarded-Proto`, and `X-Forwarded-Host` are used only when the immediate peer address matches `ECHO_TRUSTED_PROXIES`.

The setting accepts comma-separated exact IPs or IPv4/IPv6 CIDRs, for example:

```text
ECHO_TRUSTED_PROXIES=127.0.0.1,10.0.0.0/8,2001:db8::/32
```

The prototype supports the common **single trusted reverse-proxy hop** model. Do not copy broad network ranges from examples without understanding the actual Docker/host network. Incorrect trust configuration can allow spoofed client identity or scheme information.

## HTTPS and server-delivered JavaScript

Serve ECHO only over HTTPS when it is reachable across an untrusted network. Without HTTPS, an active attacker can replace the JavaScript and steal plaintext or keys. The server itself speaks plain HTTP and expects a reverse proxy to terminate TLS. `ECHO_ENABLE_HSTS` therefore only takes effect behind a trusted proxy that sends `X-Forwarded-Proto: https`.

Configure the proxy for TLS 1.3 with the hybrid post-quantum key exchange X25519MLKEM768. An attacker who records traffic today then cannot decrypt it later with a quantum computer. Caddy 2.10 and later offers it by default, and so does nginx built with OpenSSL 3.5 or later. Current Chrome, Edge, Firefox and Safari support it. [deploy/caddy/Caddyfile.example](deploy/caddy/Caddyfile.example) shows the setting.

HTTPS does not solve the stronger web-E2EE limitation that the same server delivering the application also delivers the JavaScript performing encryption. A compromised or malicious ECHO server could serve modified code that exfiltrates plaintext or secrets.

### Verifying the client

Each build writes `SHA256SUMS`, with the hash of every client file. The build is reproducible, so a build of the same release gives the same list. To check what a server sends, build the release that its footer names and compare:

```bash
git checkout v2.1.0
npm ci --prefix app && npm run build --prefix app
node app/scripts/verify-client.mjs https://echo.example.com
```

The check shows what the server sent to you at that moment. A malicious server can still send other files to someone else.

## Metadata and endpoint limitations

ECHO hides message content from an honest server, but it is not an anonymity system. Infrastructure can still observe metadata such as request timing, ciphertext size, expiry choice, burn policy, and network addresses before pseudonymization in the application database.

ECHO cannot protect plaintext from:

- a compromised browser or operating system;
- malicious browser extensions;
- screenshots or screen recording;
- clipboard history or clipboard-sync services;
- a recipient who copies the plaintext;
- malicious JavaScript served by a compromised hosting environment.

The complete share link is a bearer secret. Anyone who obtains it can derive the reveal proof and decryption key.

## Logging and observability

`ECHO_LOG_LEVEL` accepts `off`, `error`, or `info`. Structured logs are deliberately minimal and do not intentionally include:

- plaintext;
- ciphertext;
- echo IDs;
- access proofs or hashes;
- master secrets;
- complete share URLs;
- raw client IP addresses.

Events contain only operational information such as action type, status, TTL/burn policy where relevant, and request duration. Log output from dependencies is disabled. An integration test checks the output for the values above. No analytics or remote telemetry service is included.

## Expiry cleanup

Expiry is enforced on reveal and stale rows are opportunistically cleaned during normal activity. For idle deployments, run this periodically with cron, systemd or another scheduler:

```bash
docker compose exec -T echo /echo-server cleanup
```

Without Docker, run `echo-server cleanup` with the same environment as the server. The command removes expired echoes and old rate-limit rows and performs a passive WAL checkpoint.

## Backup policy

For the prototype, the recommended policy is **do not back up the transient SQLite message database**. Source code and configuration should be backed up separately.

If an operator nevertheless snapshots `/var/lib/echo`, deleted one-time ciphertext may persist in that snapshot until the backup itself is destroyed. Because the master secret is never intentionally stored server-side, such bytes should remain encrypted, but this is weaker than claiming that every physical copy has disappeared.

## Container and deployment hardening

The production image contains only the server executable and the built client: no shell, package manager or language runtime. Build images are pinned by digest. The process runs as an unprivileged user. Compose adds a read-only root filesystem, a dedicated writable data volume, no Linux capabilities, `no-new-privileges`, and conservative resource/process limits. These settings reduce accidental exposure but are not a substitute for host patching or network controls.

## Implementation safeguards

- First-party Rust code, including tests, forbids `unsafe`. Dependencies do contain `unsafe` code, and SQLite is written in C; see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#unsafe-code).
- SQL statements are string literals with bound parameters. SQLx rejects run-time strings at compile time unless a caller opts out, and a regression test forbids opting out.
- Access proofs are compared in constant time. The server stores only their SHA-256 hash.
- The page sends `require-trusted-types-for 'script'` and `trusted-types 'none'`. Browsers that support Trusted Types refuse every string that would reach `innerHTML`, a script URL or another sink, so a bug in the client cannot turn message text into code. The client renders messages with `textContent`.
- The client clears the byte arrays that held the master secret, the Argon2id output and the plaintext once Web Crypto has copied them. JavaScript strings, such as the message on the screen, cannot be cleared.
- CI checks dependencies for known vulnerabilities and unexpected licenses.

[docs/TESTING.md](docs/TESTING.md) describes the test suites. Automated accessibility smoke tests do not replace manual testing with assistive technologies such as NVDA or VoiceOver.

## Reporting a vulnerability

Do not publish real secrets, complete ECHO links, or exploit details in a public issue. Report vulnerabilities privately to the project owner and use non-sensitive test data in reproductions.
