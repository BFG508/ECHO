# Remaining checks

The migration from PHP to Rust is verified. Unit, integration, concurrency and regression tests passed on Ubuntu 24.04, Windows 2025 and macOS 15 in [this CI run](https://github.com/BFG508/ECHO/actions/runs/52365559386), together with the browser tests, the dependency audit and the container image.

Release 2.1.0 passed every check on Windows 11 on 2026-12-31, without pushing anything:

- Formatting, Clippy and `cargo doc` without warnings, `tsc` without errors, and `cargo deny`, `cargo machete` and `npm audit` without findings.
- Every unit, integration, concurrency, regression and browser test, in Chromium, Firefox and WebKit. The browser tests fail on any console error, warning or security policy violation.
- `cargo geiger`: no `unsafe` code in `echo-server`. Dependencies such as Tokio and SQLite use it.
- axe: no WCAG 2.2 AA violation on any screen, in light and dark, at 320 and 1280 pixels.
- Lighthouse: 99 for performance and 100 for accessibility, best practices and SEO on mobile, and 100 for all four on desktop.
- The served JavaScript uses no syntax newer than the browsers that the README lists.
- Docker Desktop: the container starts, passes its health check and cleanup, keeps echoes across a restart, burns a one-time echo once, and serves a client identical to the Windows build.

These checks are still open:

- [ ] Confirm the same in CI, including the job "Identical client builds" on Ubuntu, Windows and macOS.
- [ ] Complete the [manual accessibility pass](docs/TESTING.md#manual-accessibility-pass) with a screen reader, including the passphrase field.
- [ ] Time the Argon2id step on a low-end phone. On a desktop it takes about one second.
