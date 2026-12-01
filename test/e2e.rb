#!/usr/bin/env ruby
# frozen_string_literal: true

# End-to-end stdio JSON-RPC test for openmidi_mcp against offline OpenMIDI fixtures.
require "json"
require "open3"

crate_dir = ARGV[0] || "crate"
target_dir = ENV["CARGO_TARGET_DIR"] || File.expand_path("../rmcp_dsl/target", __dir__)
bin = ENV["OPENMIDI_BIN"]
if bin.nil? || bin.empty?
  bin = File.join(target_dir, "debug", "openmidi_mcp")
  bin = File.join(crate_dir, "target", "debug", "openmidi_mcp") unless File.exist?(bin)
end
abort "missing built binary: #{bin}" unless File.exist?(bin)

fixture_dir = File.expand_path("fixtures", __dir__)

def fail_test(msg)
  warn "FAIL: #{msg}"
  exit 1
end

def assert_eq(got, want, label)
  return if got == want

  fail_test("#{label}: expected #{want.inspect}, got #{got.inspect}")
end

def assert_true(cond, label)
  fail_test(label) unless cond
end

Open3.popen3({ "OPENMIDI_DATA_DIR" => fixture_dir }, bin) do |stdin, stdout, stderr, wait_thr|
  req_id = 0
  call = lambda do |method, params = nil|
    req_id += 1
    msg = { jsonrpc: "2.0", id: req_id, method: method }
    msg[:params] = params unless params.nil?
    stdin.puts(JSON.generate(msg))
    stdin.flush
    loop do
      line = stdout.gets
      fail_test("EOF waiting for #{method}; stderr: #{stderr.read}") unless line
      parsed = JSON.parse(line)
      return parsed if parsed["id"] == req_id
    end
  end

  # 1. Initialize handshake
  init = call.call("initialize", {
    protocolVersion: "2025-03-26",
    capabilities: {},
    clientInfo: { name: "openmidi-e2e", version: "0.1.0" },
  })
  assert_eq(init.dig("result", "serverInfo", "name"), "openmidi_mcp", "serverInfo.name")
  stdin.puts(JSON.generate({ jsonrpc: "2.0", method: "notifications/initialized" }))
  stdin.flush

  # 2. List tools, resources, and templates
  tools_resp = call.call("tools/list")
  tool_names = tools_resp.dig("result", "tools").map { |t| t["name"] }.sort
  assert_eq(
    tool_names,
    %w[announce_midi_spec database_stats describe_device_accessible find_cc get_device list_brands resolve_cc_spec screen_reader_cc_index search_devices sync_database],
    "tools/list"
  )

  res_resp = call.call("resources/list")
  assert_eq(res_resp.dig("result", "resources").map { |r| r["uri"] }, ["openmidi://brands"], "resources/list")

  tmpl_resp = call.call("resources/templates/list")
  assert_eq(
    tmpl_resp.dig("result", "resourceTemplates").map { |r| r["uriTemplate"] }.sort,
    ["openmidi://accessible/{brand}/{model}", "openmidi://device/{brand}/{model}"],
    "resources/templates/list"
  )

  # 3. database_stats
  stats_resp = call.call("tools/call", { name: "database_stats", arguments: {} })
  stats = JSON.parse(stats_resp.dig("result", "content", 0, "text"))
  assert_eq(stats["brands"], 4, "stats.brands")
  assert_eq(stats["devices"], 4, "stats.devices")
  assert_true(stats["total_ccs"] > 50, "stats.total_ccs > 50")

  # 4. list_brands
  brands_resp = call.call("tools/call", { name: "list_brands", arguments: { query: "mer" } })
  brands = JSON.parse(brands_resp.dig("result", "content", 0, "text"))
  assert_eq(brands["returned"], 1, "list_brands(mer)")
  assert_eq(brands.dig("brands", 0, "brand"), "meris", "list_brands brand slug")

  # 5. search_devices with hardware filter
  search_resp = call.call("tools/call", { name: "search_devices", arguments: { midi_in: "5pin" } })
  found = JSON.parse(search_resp.dig("result", "content", 0, "text"))
  assert_true(found["devices"].any? { |d| d["model"] == "mobius" }, "search_devices(5pin) finds Mobius")

  # 6. get_device (both with and without CC table, display-name lookup)
  dev_resp = call.call("tools/call", {
    name: "get_device",
    arguments: { brand: "Meris", model: "Mercury 7", include_cc: false },
  })
  dev = JSON.parse(dev_resp.dig("result", "content", 0, "text"))
  assert_eq(dev["brand"], "meris", "get_device brand")
  assert_eq(dev["model"], "mercury7", "get_device model")
  assert_true(dev["cc_count"] > 10, "get_device cc_count")

  # 7. find_cc across database (by text and by CC number)
  cc_resp = call.call("tools/call", { name: "find_cc", arguments: { query: "tuner", brand: "neural" } })
  cc_hits = JSON.parse(cc_resp.dig("result", "content", 0, "text"))
  assert_true(cc_hits["returned"] >= 1, "find_cc(tuner, neural) finds Quad Cortex tuner")

  # 8. resolve_cc_spec for MC8 preset CC & expression slot
  cc_spec_resp = call.call("tools/call", {
    name: "resolve_cc_spec",
    arguments: { brand: "meris", model: "mercury7", function: "FX Enable", channel: 2 },
  })
  cc_spec = JSON.parse(cc_spec_resp.dig("result", "content", 0, "text"))
  assert_eq(cc_spec["spec"], "cc:2:14:127", "resolve_cc_spec cc")

  exp_spec_resp = call.call("tools/call", {
    name: "resolve_cc_spec",
    arguments: { brand: "meris", model: "mercury7", function: "Exp Pedal", channel: 2, mode: "exp" },
  })
  exp_spec = JSON.parse(exp_spec_resp.dig("result", "content", 0, "text"))
  assert_eq(exp_spec["spec"], "cc:2:4:0:127", "resolve_cc_spec exp")

  # 9. Out-of-range CC value returns isError
  err_resp = call.call("tools/call", {
    name: "resolve_cc_spec",
    arguments: { brand: "meris", model: "mercury7", function: "FX Enable", channel: 2, value: 10 },
  })
  assert_eq(err_resp.dig("result", "isError"), true, "out-of-range value sets isError")

  # 10. Read resource & resource template
  brands_res = call.call("resources/read", { uri: "openmidi://brands" })
  brands_json = JSON.parse(brands_res.dig("result", "contents", 0, "text"))
  assert_eq(brands_json["total_brands"], 4, "resource openmidi://brands")

  dev_res = call.call("resources/read", { uri: "openmidi://device/meris/mercury7" })
  dev_json = JSON.parse(dev_res.dig("result", "contents", 0, "text"))
  assert_eq(dev_json["model"], "mercury7", "resource openmidi://device/meris/mercury7")

  # 11. Completion for resource template
  comp_resp = call.call("completion/complete", {
    ref: { type: "ref/resource", uri: "openmidi://device/{brand}/{model}" },
    argument: { name: "brand", value: "me" },
  })
  assert_eq(comp_resp.dig("result", "completion", "values"), ["meris"], "completion brand=me")

  # 12. Screen-reader device description (plain + aria_html)
  a11y_plain_resp = call.call("tools/call", {
    name: "describe_device_accessible",
    arguments: { brand: "meris", model: "mercury7", detail: "standard", section: "all", format: "plain" },
  })
  a11y_plain = a11y_plain_resp.dig("result", "content", 0, "text")
  assert_true(a11y_plain.include?("Meris Mercury 7"), "a11y plain includes device name")
  assert_true(a11y_plain.include?("quarter-inch TRS"), "a11y plain expands TRS")
  assert_true(!a11y_plain.include?("|"), "a11y plain avoids pipe tables")

  a11y_html_resp = call.call("tools/call", {
    name: "describe_device_accessible",
    arguments: { brand: "meris", model: "mercury7", detail: "full", format: "aria_html" },
  })
  a11y_html = a11y_html_resp.dig("result", "content", 0, "text")
  assert_true(a11y_html.include?("aria-live=\"polite\""), "a11y html includes aria-live status")
  assert_true(a11y_html.include?("<th scope=\"col\">CC Number</th>"), "a11y html includes scoped headers")

  # 13. Screen-reader CC index & spoken MIDI spec announcements
  cc_idx_resp = call.call("tools/call", {
    name: "screen_reader_cc_index",
    arguments: { brand: "meris", model: "mercury7", group_by: "type", format: "plain" },
  })
  cc_idx = cc_idx_resp.dig("result", "content", 0, "text")
  assert_true(cc_idx.include?("Group:"), "screen_reader_cc_index groups controls")

  ann_resp = call.call("tools/call", {
    name: "announce_midi_spec",
    arguments: { spec: "cc:2:14:127", brand: "meris", model: "mercury7", verbosity: "normal" },
  })
  ann = ann_resp.dig("result", "content", 0, "text")
  assert_true(ann.include?("FX Enable") && ann.include?("Channel 2"), "announce_midi_spec resolves FX Enable")

  # 14. Accessible resource template + prompt
  acc_res = call.call("resources/read", { uri: "openmidi://accessible/meris/mercury7" })
  acc_text = acc_res.dig("result", "contents", 0, "text")
  assert_true(acc_text.include?("Meris Mercury 7") && !acc_text.include?("|"), "openmidi://accessible resource")

  prompts_resp = call.call("prompts/list")
  assert_eq(prompts_resp.dig("result", "prompts").map { |p| p["name"] }, ["accessible_walkthrough"], "prompts/list")

  prompt_get = call.call("prompts/get", {
    name: "accessible_walkthrough",
    arguments: { device: "Meris Mercury 7", verbosity: "brief" },
  })
  prompt_text = prompt_get.dig("result", "messages", 0, "content", "text")
  assert_true(prompt_text.include?("describe_device_accessible"), "prompts/get accessible_walkthrough")

  stdin.close
  wait_thr.join
end

puts "PASS: openmidi_mcp e2e (14 checks)"
