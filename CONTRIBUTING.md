# Contributing to ECHO

Thank you for contributing to ECHO. Security properties are part of the product contract rather than optional implementation details. Changes that weaken those properties must not be merged merely to make a feature or test pass.

## Development rules

Source code, identifiers, database names, inline comments, and docstrings must be written in English. Keep public technical documentation consistent with the terminology already used by the repository.

Rust code must pass `rustfmt` and Clippy without warnings, and TypeScript must pass the strict compiler options in `app/tsconfig.json`:

```bash
make lint
```

`unsafe` Rust is forbidden in first-party code, without exceptions. Production code must not use `unwrap`, `expect` or `panic!`; Clippy enforces this. Tests may.

Put every test in `tests/`, not next to the code it covers.

Ask before adding a dependency. It has to pass `make audit`.

## Security invariants

Preserve the following invariants in every change:

- Plaintext encryption and decryption happen on the client side.
- The master secret must never be sent to the backend, persisted server-side, or written to logs.
- The backend must remain unable to recover message plaintext from stored data alone.
- Decrypted, user-controlled content must be rendered as text. Do not introduce `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `srcdoc`, `document.write`, `eval`, or equivalent executable sinks for message content.
- Keep Trusted Types in the page's content security policy. Build the DOM with `createElement` and `textContent`.
- New links must keep opening in later releases. Add a fixed sample link to `tests/unit/crypto.test.mjs` for every new format.
- SQL must be a string literal with bound parameters. Do not use `AssertSqlSafe` or `QueryBuilder` in the server.
- Do not weaken access-proof validation, expiry/burn semantics, rate limiting, origin/proxy validation, security headers, or cryptographic authentication to make a feature pass.
- Do not put secrets, plaintext, access proofs, or sensitive request material in logs or error messages.

## Testing expectations

Before opening a pull request, run:

```bash
make test
make test-e2e
```

See [docs/TESTING.md](docs/TESTING.md) for the individual suites and for Windows without `make`.

For security-sensitive code, add a regression test that fails before the fix and passes after it. Do not replace a meaningful test with a weaker assertion, skip, or broad exception.

## Pull requests

Keep pull requests focused. In the description, explain:

- what changed and why;
- which security boundaries are touched;
- which tests were added or updated;
- whether database, cryptographic, API, deployment, or browser behavior changes;
- any compatibility or migration implications.

A pull request is ready for review only when CI is green.
