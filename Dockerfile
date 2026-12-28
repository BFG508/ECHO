# syntax=docker/dockerfile:1

# 1. Web client. The output is plain files, so it is built once on the host platform.
FROM --platform=$BUILDPLATFORM node:22-alpine@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400 AS app
WORKDIR /src/app
COPY app/package.json app/package-lock.json ./
RUN npm ci --no-audit --no-fund --ignore-scripts
COPY app/ ./
RUN npm run build

# 2. Server, linked statically against musl.
FROM rust:1.100.0-alpine@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS server
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY VERSION ./
COPY rust/Cargo.toml rust/Cargo.lock rust/build.rs rust/
COPY rust/migrations/ rust/migrations/
COPY rust/src/ rust/src/
# Cargo.toml names the test targets, which must exist but are not compiled here.
RUN mkdir -p tests/unit tests/integration tests/red_team tests/e2e /out/data \
    && touch tests/unit/main.rs tests/integration/main.rs tests/red_team/regression.rs tests/e2e/echo.rs \
    && cargo build --release --locked --manifest-path rust/Cargo.toml --bin echo-server \
    && cp rust/target/release/echo-server /out/echo-server

# 3. Runtime: the executable and the client. No shell, package manager or language runtime.
FROM scratch
COPY --from=server /out/echo-server /echo-server
COPY --from=app /src/app/dist /srv/echo
# 33 is www-data, which owned the data volume in the PHP image. Keeping it lets
# existing volumes work without changing file ownership.
COPY --from=server --chown=33:33 /out/data /var/lib/echo

ENV ECHO_APP_ENV=production \
    ECHO_BIND_ADDR=0.0.0.0:8080 \
    ECHO_DSN=sqlite:/var/lib/echo/echo.sqlite \
    ECHO_STATIC_DIR=/srv/echo

USER 33:33
VOLUME ["/var/lib/echo"]
EXPOSE 8080
STOPSIGNAL SIGTERM

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD ["/echo-server", "healthcheck"]

ENTRYPOINT ["/echo-server"]
CMD ["serve"]
