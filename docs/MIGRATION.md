# Migration from PHP to Rust

What changed between release 1.1.2 (PHP) and the Rust backend. For the reasons, see [ADR 0001](adr/0001-rust-backend.md). For upgrade and rollback steps, see [DATABASE.md](DATABASE.md#upgrading-from-php-112-or-earlier).

## How equivalence was checked

Before PHP was removed, 96 requests were sent to the PHP backend and recorded with their responses. They cover routes, methods, CORS, proxies, JSON edge cases, field limits, reveals and rate limiting. The Rust server returned the same status and body for all 96, and the same headers for 90; the other six are listed below.

91 of these exchanges are stored in `tests/fixtures/php-1.1.2-contract.json` and run with every test. A message encrypted by the 1.1.2 client and a database with the 1.1.2 schema are tested as well.

## Intended differences

| Area | PHP | Rust |
|---|---|---|
| Empty 204 responses | `Content-Type: text/html` | No `Content-Type` |
| Static files | Headers came from Apache | Same headers from the server, plus `Cache-Control: no-cache`, `ETag` and gzip |
| Unknown static paths | Apache's HTML error page | JSON 404, like the PHP front controller |
| Fields ending in a newline | Accepted by some checks | Rejected with 400 |
| Expiry while waiting for the lock | Up to 5 seconds late | Exact |
| Stalled request bodies | Handled by Apache | 408 `request_timeout` after 30 seconds |
| Unusable database | 500 on each request | The server does not start |
| `ECHO_DSN` | Any PDO DSN, though only SQLite worked | `sqlite:<file>` only |
| Default database | `backend/var/echo.sqlite` | `var/echo.sqlite` |
| Container port | 80 | 8080 |
| Log lines | `[ECHO] {"ts":…,"level":"info"}` | `{"timestamp":…,"level":"INFO"}`; event names and fields are the same |
| Cleanup | `php backend/bin/cleanup.php` | `echo-server cleanup` |

New variables: `ECHO_BIND_ADDR`, `ECHO_STATIC_DIR`, `ECHO_MAX_CONNECTIONS` and `ECHO_DB_BUSY_TIMEOUT_MS`. All existing ones keep their names, defaults and ranges.

## Measurements

Taken on 2026-12-28 on one Windows 11 computer with 8 logical processors, with 2,000-character ciphertexts and a new connection for each request. The PHP figures come from its single-threaded development server, because Apache was not available. They show the cost per request, not what a production Apache deployment could sustain.

| | PHP 8.4 development server | Rust |
|---|---|---|
| Create, 1 client, median | 14.2 ms | 1.8 ms |
| Reveal, 1 client, median | 14.2 ms | 1.9 ms |
| Create, 32 clients | 74 requests/s | 802 requests/s |
| Reveal, 32 clients | 72 requests/s | 856 requests/s |
| Memory when idle | 16.4 MB | 10.2 MB |
| Memory after the test | 19.4 MB | 13.9 MB |

The statically linked Linux executable is 4.4 MB. The size of the container image has not been measured.

## Checklist

- [x] Audit the repository and record PHP behavior
- [x] Configuration, storage and migrations
- [x] API, validation and rate limiting
- [x] Origin, proxy, header and logging controls
- [x] Client build into a single output directory
- [x] Tests ported and extended
- [x] Docker, Compose and CI definitions
- [x] PHP and Python removed
- [x] Documentation
- [ ] First run of the container image and CI workflow (neither could run on the machine used for the migration)
