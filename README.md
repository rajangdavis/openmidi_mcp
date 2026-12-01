# openmidi_mcp

An [`rmcp_dsl`](https://github.com/rajangdavis/rmcp_dsl)-compiled Rust MCP server over the community-maintained [Morningstar Engineering OpenMIDI](https://github.com/Morningstar-Engineering/openmidi) database (600+ pedals, amps, synths, and 26,000+ CC definitions, Apache-2.0).

Query any device's exact CC numbers, min/max ranges, PC layout, and TRS/5-pin/USB MIDI specs, and resolve device functions into validated `cc:<ch>:<cc>:<val>` or expression `cc:<ch>:<cc>:<min>:<max>` specs.

## Quick start

```sh
# Optional: pre-fetch the full OpenMIDI database into ./data
# (otherwise the server auto-caches it into ~/.cache/openmidi-mcp on first query)
make fetch-data

# Validate DSL, compile Rust crate (--locked against rmcp_dsl's vetted lock), run unit + stdio E2E tests
make check

# Run over stdio
make run
```

Built with [`rmcp_dsl`](https://github.com/rajangdavis/rmcp_dsl) (Ruby DSL compiled to Rust [`rmcp`](https://crates.io/crates/rmcp)).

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
| `openmidi://device/{brand}/{model}` | MCP resource template (with `completion/complete` for brand & model slugs) |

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
