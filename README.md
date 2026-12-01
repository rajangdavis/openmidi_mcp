# openmidi_mcp

An [`rmcp_dsl`](https://github.com/rajangdavis/rmcp_dsl)-compiled Rust MCP server over the community-maintained [Morningstar Engineering OpenMIDI](https://github.com/Morningstar-Engineering/openmidi) database (600+ pedals, amps, synths, and 26,000+ CC definitions, Apache-2.0).

Query any device's exact CC numbers, min/max ranges, PC layout, and TRS/5-pin/USB MIDI specs, and resolve device functions into validated `cc:<ch>:<cc>:<val>` or expression `cc:<ch>:<cc>:<min>:<max>` specs.

## Prebuilt binaries & installing

Tagging a release (`git tag v0.1.0 && git push --tags`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which compiles and publishes stripped release archives + `SHA256SUMS.txt` directly from the self-contained Rust crate in `crate/` (no Ruby, `rmcp_dsl`, or `r2r-core` required in CI):

- `aarch64-apple-darwin` (macOS Apple Silicon)
- `x86_64-apple-darwin` (macOS Intel)
- `x86_64-unknown-linux-gnu` (Linux x86_64)
- `aarch64-unknown-linux-gnu` (Linux ARM64)
- `x86_64-pc-windows-msvc` (Windows x86_64)

Or build/install directly with Cargo (no Ruby needed):

```sh
cargo install --path crate --locked
```

## Developing from the `rmcp_dsl` source

Source of truth is `openmidi_mcp.rbst` + `bindings/openmidi_{model,store,query,spec,a11y_text,a11y_doc,a11y_announce}.rs`, compiled with [`rmcp_dsl`](https://github.com/rajangdavis/rmcp_dsl) (Ruby DSL compiled to Rust [`rmcp`](https://crates.io/crates/rmcp)):

```sh
# Regenerate crate/ after editing openmidi_mcp.rbst or bindings/openmidi_*.rs
make emit

# Optional: pre-fetch the full OpenMIDI database into ./data
# (otherwise the server auto-caches it into ~/.cache/openmidi-mcp on first query)
make fetch-data

# Validate DSL, verify crate/ matches rmcp_dsl output byte-for-byte, run Rust unit + stdio E2E tests
make check

# Build a stripped local release tarball under dist/
make release

# Run over stdio
make run
```

## Data directory resolution

1. `OPENMIDI_DATA_DIR` environment variable (if set)
2. `./data` (if `all.json` exists there)
3. `~/.cache/openmidi-mcp` (auto-downloaded from `Morningstar-Engineering/openmidi` on first query, or refreshed via `sync_database`)

## Tools & Resources

| Capability | Description |
|---|---|
| `list_brands` | List OpenMIDI brands with slugs and device counts |
| `search_devices` | Search devices by name/brand/type with `midi_in`, `midi_clock`, and `midi_thru` filters |
| `get_device` | Full MIDI implementation (connectors, MIDI channel instructions, PC docs, CC table) |
| `find_cc` | Search CC definitions by function/description across one device or the full database |
| `resolve_cc_spec` | Resolve a device + function + channel into a validated `cc:<ch>:<cc>:<val>` or expression `cc:<ch>:<cc>:<min>:<max>` spec |
| `sync_database` | Download/refresh `mapping.json` and `all.json` from upstream OpenMIDI |
| `database_stats` | Report active data path, brand count, device count, and total CC count |
| `openmidi://brands` | MCP resource listing all brands |
| `describe_device_accessible` | Screen-reader-friendly device summary, step-by-step channel setup, PC docs, and CCs (`plain` prose or semantic `aria_html` with landmarks & `aria-live`) |
| `screen_reader_cc_index` | Navigable, grouped screen-reader index of a device's Control Change messages (`plain` or `aria_html`) |
| `announce_midi_spec` | Translate compact MIDI specs (`cc:<ch>:<cc>:<val>`, `cc:<ch>:<cc>:<min>:<max>`, `pc:<ch>:<prog>`) into spoken announcements verified against OpenMIDI |
| `accessible_walkthrough` | MCP prompt guiding assistants to respond in VoiceOver/NVDA-friendly linear prose with spoken MIDI announcements |
| `openmidi://device/{brand}/{model}` | MCP resource template (JSON implementation, with `completion/complete` for brand & model slugs) |
| `openmidi://accessible/{brand}/{model}` | MCP resource template (screen-reader plain-text reference, with `completion/complete`) |

## Code Mode example

```js
// Resolve validated CC & expression specs across multiple devices in one turn:
const [bypass, exp, tuner] = await Promise.all([
  tools.openmidi.resolve_cc_spec({ brand: "meris", model: "mercury7", function: "FX Enable", channel: 2 }),
  tools.openmidi.resolve_cc_spec({ brand: "meris", model: "mercury7", function: "Exp Pedal", channel: 2, mode: "exp" }),
  tools.openmidi.resolve_cc_spec({ brand: "neuraldsp", model: "quadcortex", function: "Tuner", channel: 1 }),
]).then((rs) => rs.map((r) => JSON.parse(r)));

return {
  messages: [bypass.spec, tuner.spec],
  expression: [exp.spec],
};
```
