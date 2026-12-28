# ECHO migration verification

This checklist records the remaining checks at the time of the Rust migration.
For each completed item, record the commit, platform and CI run or local result.
See [Testing](docs/TESTING.md) for prerequisites and browser setup.

## 1. Review the first CI run

The workflow passed static validation. A push to `main` triggers
[GitHub Actions](https://github.com/BFG508/ECHO/actions/workflows/ci.yml).

- [ ] Confirm the run matches the pushed commit and completed without skipped jobs.
- [ ] Check formatting, Clippy, TypeScript, dependency audit, browser tests and the container job.
- [ ] Confirm the test matrix passed on Ubuntu 24.04, Windows 2025 and macOS 15.

## 2. Verify Linux and macOS behavior

The Linux binary compiled. Native test runs on Linux and macOS are pending.
Use the matrix logs for covered checks and run missing checks on each platform.

- [ ] Confirm unit, integration, concurrency and regression tests pass on Linux.
- [ ] Confirm the same suites pass on macOS.
- [ ] Verify the Unix shutdown test actually ran and passed on both systems.
      The output must show one passing test, not zero matching tests.

```sh
cargo test --locked --manifest-path rust/Cargo.toml --test integration sigterm_stops_the_server_cleanly
```

## 3. Build and run Docker

Compose configuration validation passed. Image build and runtime behavior remain unverified.
Use an isolated Compose project and a dedicated test secret for `ECHO_RATE_LIMIT_SECRET`.

- [ ] Run `docker compose -p echo-check up --build -d` and check `docker compose -p echo-check ps`.
- [ ] Confirm `http://localhost:8080/api/health` returns HTTP 200 and the UI loads.
- [ ] Create a reusable test echo, retain its link, run `docker compose -p echo-check restart echo`
      and verify the link still opens after restart.
- [ ] Verify a single-use echo opens once and a second reveal fails.
- [ ] Stop the test deployment with `docker compose -p echo-check down`.

## 4. Resolve the Windows MSYS Make failure

`make test-race` failed when MSYS Make did not pass the Windows temporary directory.
The same tests passed when invoked through Cargo.

- [ ] Compare `TEMP`, `TMP` and `TMPDIR` in the shell and Make recipe. Verify the
      test process can create files in the selected Windows directory.
- [ ] Fix the environment handoff and compare both commands from the same checkout.
      Confirm both run the same nonzero number of tests and pass.

```sh
make test-race
cargo test --locked --manifest-path rust/Cargo.toml --test integration race_
```

## 5. Exercise the remaining Make targets

Already passed locally: `make test-unit`, `make test-regression` and `make audit`.
Use a disposable checkout and a temporary SQLite database for maintenance checks.

- [ ] Run `make build-app`, `make build-server` and `make build` from a clean checkout.
- [ ] Start `make dev` and `make serve` separately. Check the UI and health endpoint, then stop each server.
- [ ] Run `make fmt`, check the diff and run `make lint`.
- [ ] Run `make test-integration` and `make test`.
- [ ] Run `make test-e2e` with Chromium, Firefox and WebKit installed.
- [ ] Run `make cleanup-expired` against test data and verify only expired echoes disappear.
- [ ] Run `make clean`, then rebuild to verify generated files are reproducible.
