# Third-party notices

ECHO contains a vendored QR encoder used only to render share links locally in the browser. The server executable is also linked with the Rust crates and the SQLite library listed below.

## QRCode for JavaScript

Copyright (c) 2009 Kazuhiko Arase.

Licensed under the MIT License. Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Rust crates

The server uses these crates directly. `rust/Cargo.lock` lists the exact versions and all indirect dependencies, and `rust/deny.toml` restricts their licenses.

| License | Crates |
|---|---|
| MIT | axum, http-body-util, hyper, hyper-util, tokio, tower, tower-http, tracing, tracing-subscriber |
| MIT or Apache-2.0 | base64, hmac, serde, serde_json, sha2, sqlx, thiserror |
| BSD-3-Clause | subtle |

These licenses require their notices to accompany distributed binaries. This repository distributes source code only. Anyone who publishes a compiled server or a container image must include the license texts of all linked crates.

## SQLite

The `libsqlite3-sys` crate (MIT) bundles SQLite, which is in the public domain.
