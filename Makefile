CARGO_MANIFEST := --manifest-path rust/Cargo.toml
CARGO_TEST := cargo test --locked $(CARGO_MANIFEST)

# MSYS2 make started from Git Bash receives an almost empty environment. Without
# TEMP and TMP, Windows programs try to create temporary files in C:\Windows.
ifeq ($(TEMP)$(TMP),)
ifneq ($(SYSTEMROOT),)
export TEMP := /tmp
export TMP := /tmp
endif
endif

.PHONY: build build-app build-server dev serve test test-unit test-integration test-race \
	test-regression test-e2e lint fmt audit clean cleanup-expired

build: build-app build-server

build-app: app/node_modules
	npm run build --prefix app

build-server:
	cargo build --release --locked $(CARGO_MANIFEST)

app/node_modules: app/package-lock.json
	npm ci --prefix app --no-audit --no-fund
	@touch $@

dev: build-app
	cargo run --locked $(CARGO_MANIFEST)

serve: build
	./rust/target/release/echo-server

test: lint test-unit test-integration test-regression

test-unit: app/node_modules
	$(CARGO_TEST) --test unit
	npm test --prefix app

test-integration:
	$(CARGO_TEST) --test integration

test-race:
	$(CARGO_TEST) --test integration race_

test-regression:
	$(CARGO_TEST) --test regression

# Several browsers at once are slow to start, so only a few run in parallel.
test-e2e: build-app
	$(CARGO_TEST) --test e2e -- --test-threads=4

lint: app/node_modules
	cargo fmt --all $(CARGO_MANIFEST) -- --check
	cargo clippy --workspace --all-targets --all-features --locked $(CARGO_MANIFEST) -- -D warnings
	npm run typecheck --prefix app

fmt:
	cargo fmt --all $(CARGO_MANIFEST)

# Needs cargo-deny and cargo-machete.
audit:
	cargo deny $(CARGO_MANIFEST) --all-features --locked check
	cargo machete rust
	npm audit --prefix app
	npm audit --prefix tests/e2e

cleanup-expired:
	cargo run --release --locked $(CARGO_MANIFEST) -- cleanup

clean:
	cargo clean $(CARGO_MANIFEST)
	rm -rf app/node_modules app/dist tests/e2e/node_modules
