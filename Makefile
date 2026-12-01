.PHONY: check-fast emit emit-check check-build e2e check build release run fetch-data clean

RMCP_DSL := ruby -I../rmcp_dsl/lib ../rmcp_dsl/exe/rmcp_dsl
export CARGO_TARGET_DIR ?= $(abspath ../rmcp_dsl/target)
export RUSTFLAGS ?= -Dwarnings

OPENMIDI_RAW := https://raw.githubusercontent.com/Morningstar-Engineering/openmidi/master/data

# Fast Ruby-only DSL validation (matches dsl-check-projected).
check-fast:
	$(RMCP_DSL) check openmidi_mcp.rbst

# Regenerate the standalone pure-Rust crate/ from openmidi_mcp.rbst + bindings/openmidi.rs.
emit:
	rm -rf crate
	$(RMCP_DSL) build --emit-only openmidi_mcp.rbst -o crate

# Verify committed crate/ matches rmcp_dsl output byte-for-byte.
emit-check:
	rm -rf build/emit-check
	$(RMCP_DSL) build --emit-only openmidi_mcp.rbst -o build/emit-check
	diff -ru crate build/emit-check

# Verify crate/ is in sync, run Rust unit tests, and build the binary (matches dsl-build-projected).
check-build: emit-check
	cargo test --manifest-path crate/Cargo.toml --locked
	cargo build --manifest-path crate/Cargo.toml --locked

# Full stdio MCP protocol end-to-end test against offline fixtures.
e2e: check-build
	ruby test/e2e.rb crate

check: check-fast e2e

build:
	cargo build --manifest-path crate/Cargo.toml --locked

# Build a stripped local release binary and tarball under dist/ for this host target.
release:
	CARGO_PROFILE_RELEASE_STRIP=symbols CARGO_PROFILE_RELEASE_LTO=thin cargo build --manifest-path crate/Cargo.toml --release --locked
	@host=$$(rustc -vV | awk '/^host:/ { print $$2 }'); \
	stage="dist/openmidi_mcp-$$host"; \
	rm -rf "$$stage" && mkdir -p "$$stage"; \
	cp "$(CARGO_TARGET_DIR)/release/openmidi_mcp" "$$stage/"; \
	cp README.md "$$stage/"; \
	tar -C dist -czf "dist/openmidi_mcp-$$host.tar.gz" "openmidi_mcp-$$host"; \
	rm -rf "$$stage"; \
	echo "Built dist/openmidi_mcp-$$host.tar.gz"

run: build
	$(CARGO_TARGET_DIR)/debug/openmidi_mcp

# Download the latest full OpenMIDI database (600+ devices, 26,000+ CCs) into ./data.
fetch-data:
	mkdir -p data
	curl -fsSL $(OPENMIDI_RAW)/mapping.json -o data/mapping.json
	curl -fsSL $(OPENMIDI_RAW)/all.json -o data/all.json
	@echo "Fetched OpenMIDI database into $(CURDIR)/data"

clean:
	rm -rf build dist
