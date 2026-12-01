.PHONY: check-fast check-build e2e check build run fetch-data clean

RMCP_DSL := ruby -I../rmcp_dsl/lib ../rmcp_dsl/exe/rmcp_dsl
export CARGO_TARGET_DIR ?= $(abspath ../rmcp_dsl/target)
export RUSTFLAGS ?= -Dwarnings

OPENMIDI_RAW := https://raw.githubusercontent.com/Morningstar-Engineering/openmidi/master/data

# Fast Ruby-only DSL validation (matches dsl-check-projected).
check-fast:
	$(RMCP_DSL) check openmidi_mcp.rbst

# Emit the Rust crate, run Rust unit tests, and build the binary (matches dsl-build-projected).
check-build:
	$(RMCP_DSL) build openmidi_mcp.rbst -o build/openmidi_mcp
	cargo test --manifest-path build/openmidi_mcp/Cargo.toml --locked

# Full stdio MCP protocol end-to-end test against offline fixtures.
e2e: check-build
	ruby test/e2e.rb build/openmidi_mcp

check: check-fast e2e

build:
	$(RMCP_DSL) build openmidi_mcp.rbst -o build/openmidi_mcp

run: build
	$(CARGO_TARGET_DIR)/debug/openmidi

# Download the latest full OpenMIDI database (600+ devices, 26,000+ CCs) into ./data.
fetch-data:
	mkdir -p data
	curl -fsSL $(OPENMIDI_RAW)/mapping.json -o data/mapping.json
	curl -fsSL $(OPENMIDI_RAW)/all.json -o data/all.json
	@echo "Fetched OpenMIDI database into $(CURDIR)/data"

clean:
	rm -rf build
