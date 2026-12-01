#![allow(dead_code)]
//! OpenMIDI database loader, normalizer, search index, and MIDI CC spec resolver.
//!
//! Reads Morningstar Engineering's OpenMIDI `mapping.json` and `all.json` from:
//! 1. `data_dir` (when non-empty, via `OPENMIDI_DATA_DIR`)
//! 2. `./data` (when `all.json` exists there)
//! 3. `~/.cache/openmidi-mcp` (auto-fetched on first use if absent, or refreshed via `sync_database`).

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const UPSTREAM_RAW_BASE: &str =
    "https://raw.githubusercontent.com/Morningstar-Engineering/openmidi/master/data";

#[derive(Debug, Clone, Serialize)]
struct CcEntry {
    name: String,
    cc: i64,
    min: i64,
    max: i64,
    #[serde(rename = "type")]
    cc_type: String,
    description: String,
}

#[derive(Debug, Clone, Serialize)]
struct Device {
    brand: String,
    brand_name: String,
    model: String,
    model_name: String,
    device_type: String,
    url: String,
    midi_in: Vec<String>,
    midi_out: Vec<String>,
    midi_thru: Option<bool>,
    midi_clock: Option<bool>,
    phantom_power: String,
    midi_channel_instructions: String,
    midi_mapping: String,
    pc_description: String,
    instructions: String,
    cc: Vec<CcEntry>,
}

#[derive(Debug, Clone, Serialize)]
struct BrandSummary {
    brand: String,
    name: String,
    device_count: usize,
}

#[derive(Debug, Clone)]
struct Database {
    data_dir: PathBuf,
    source: String,
    brands: Vec<BrandSummary>,
    devices: Vec<Device>,
    total_ccs: usize,
}

struct CacheSlot {
    dir: PathBuf,
    mtime: Option<SystemTime>,
    db: Arc<Database>,
}

fn cache() -> &'static RwLock<Option<CacheSlot>> {
    static CACHE: OnceLock<RwLock<Option<CacheSlot>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn parse_i64_flex(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.round() as i64))
            .unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(default),
        _ => default,
    }
}

fn parse_bool_flex(v: Option<&Value>) -> Option<bool> {
    match v {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "yes" | "true" | "y" | "1" | "supported" => Some(true),
            "no" | "false" | "n" | "0" | "none" => Some(false),
            "" => None,
            _ => Some(true),
        },
        _ => None,
    }
}

fn parse_str_flex(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|item| {
                let s = parse_str_flex(Some(item));
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn parse_ports(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Vec::new()
            } else {
                vec![trimmed.to_string()]
            }
        }
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|item| match item {
                Value::String(s) => {
                    let t = s.trim();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    }
                }
                Value::Object(map) => {
                    let name = parse_str_flex(map.get("name"));
                    let kind = parse_str_flex(map.get("type"));
                    match (name.is_empty(), kind.is_empty()) {
                        (false, false) => Some(format!("{name} ({kind})")),
                        (false, true) => Some(name),
                        (true, false) => Some(kind),
                        (true, true) => None,
                    }
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_device(
    brand_slug: &str,
    brand_name: &str,
    model_slug: &str,
    model_name: &str,
    val: &Value,
) -> Device {
    let obj = val.as_object();
    let get = |k: &str| obj.and_then(|m| m.get(k));

    let mut midi_in = parse_ports(get("midi_inputs"));
    if midi_in.is_empty() {
        midi_in = parse_ports(get("midi_in"));
    }
    let midi_out = parse_ports(get("midi_outputs"));

    let midi_thru = parse_bool_flex(get("midi_thru")).or_else(|| parse_bool_flex(get("midi-thru")));
    let midi_clock = parse_bool_flex(get("midi_clock"));
    let phantom_power = parse_str_flex(get("phantom_power"));

    let midi_channel_instructions = match get("midi_channel") {
        Some(Value::Object(m)) => parse_str_flex(m.get("instructions")),
        other => parse_str_flex(other),
    };

    let midi_mapping = match get("midi_mapping") {
        Some(Value::Object(m)) => parse_str_flex(m.get("description")),
        other => parse_str_flex(other),
    };

    let pc_description = match get("pc") {
        Some(Value::Object(m)) => parse_str_flex(m.get("description")),
        other => parse_str_flex(other),
    };

    let instructions = parse_str_flex(get("instructions"));
    let device_type = parse_str_flex(get("device_type"));
    let url = parse_str_flex(get("url"));

    let resolved_brand_name = {
        let from_doc = parse_str_flex(get("brandName"));
        if !from_doc.is_empty() {
            from_doc
        } else if !brand_name.is_empty() {
            brand_name.to_string()
        } else {
            brand_slug.to_string()
        }
    };

    let resolved_model_name = {
        let from_doc = parse_str_flex(get("modelName"));
        let alt_name = parse_str_flex(get("device_name"));
        if !from_doc.is_empty() {
            from_doc
        } else if !model_name.is_empty() {
            model_name.to_string()
        } else if !alt_name.is_empty() {
            alt_name
        } else {
            model_slug.to_string()
        }
    };

    let mut ccs = Vec::new();
    if let Some(Value::Array(items)) = get("cc") {
        for item in items {
            let Some(m) = item.as_object() else {
                continue;
            };
            let name = parse_str_flex(m.get("name"));
            let cc_num = parse_i64_flex(m.get("value"), -1);
            if cc_num < 0 || cc_num > 127 {
                continue;
            }
            let min = parse_i64_flex(m.get("min"), 0).clamp(0, 127);
            let max = parse_i64_flex(m.get("max"), 127).clamp(0, 127);
            let cc_type = parse_str_flex(m.get("type"));
            let description = parse_str_flex(m.get("description"));
            ccs.push(CcEntry {
                name,
                cc: cc_num,
                min,
                max,
                cc_type,
                description,
            });
        }
    }

    Device {
        brand: brand_slug.to_string(),
        brand_name: resolved_brand_name,
        model: model_slug.to_string(),
        model_name: resolved_model_name,
        device_type,
        url,
        midi_in,
        midi_out,
        midi_thru,
        midi_clock,
        phantom_power,
        midi_channel_instructions,
        midi_mapping,
        pc_description,
        instructions,
        cc: ccs,
    }
}

fn parse_database(
    data_dir: PathBuf,
    source: String,
    mapping_json: Option<&str>,
    all_json: &str,
) -> Result<Database, String> {
    let all_val: Value =
        serde_json::from_str(all_json).map_err(|e| format!("error: invalid all.json: {e}"))?;
    let all_obj = all_val
        .as_object()
        .ok_or_else(|| "error: all.json root must be a JSON object".to_string())?;

    let mut brand_names: BTreeMap<String, String> = BTreeMap::new();
    let mut model_names: BTreeMap<(String, String), String> = BTreeMap::new();

    if let Some(map_text) = mapping_json {
        if let Ok(map_val) = serde_json::from_str::<Value>(map_text) {
            if let Some(brands) = map_val.get("brands").and_then(|v| v.as_array()) {
                for b in brands {
                    let b_slug = parse_str_flex(b.get("value"));
                    let b_name = parse_str_flex(b.get("name"));
                    if !b_slug.is_empty() {
                        brand_names.insert(b_slug.clone(), b_name);
                    }
                    if let Some(models) = b.get("models").and_then(|v| v.as_array()) {
                        for m in models {
                            let m_slug = parse_str_flex(m.get("value"));
                            let m_name = parse_str_flex(m.get("name"));
                            if !b_slug.is_empty() && !m_slug.is_empty() {
                                model_names.insert((b_slug.clone(), m_slug), m_name);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut devices = Vec::new();
    let mut brand_counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut total_ccs = 0usize;

    for (brand_slug, models_val) in all_obj {
        let Some(models_obj) = models_val.as_object() else {
            continue;
        };
        let b_display = brand_names
            .get(brand_slug)
            .cloned()
            .unwrap_or_else(|| brand_slug.clone());
        for (model_slug, dev_val) in models_obj {
            if !dev_val.is_object() {
                continue;
            }
            let m_display = model_names
                .get(&(brand_slug.clone(), model_slug.clone()))
                .cloned()
                .unwrap_or_else(|| model_slug.clone());
            let dev = parse_device(brand_slug, &b_display, model_slug, &m_display, dev_val);
            total_ccs += dev.cc.len();
            let entry = brand_counts
                .entry(brand_slug.clone())
                .or_insert_with(|| (dev.brand_name.clone(), 0));
            entry.1 += 1;
            devices.push(dev);
        }
    }

    devices.sort_by(|a, b| a.brand.cmp(&b.brand).then_with(|| a.model.cmp(&b.model)));

    let mut brands: Vec<BrandSummary> = brand_counts
        .into_iter()
        .map(|(brand, (name, device_count))| BrandSummary {
            brand,
            name,
            device_count,
        })
        .collect();
    brands.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));

    Ok(Database {
        data_dir,
        source,
        brands,
        devices,
        total_ccs,
    })
}

fn default_cache_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("openmidi-mcp");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".cache").join("openmidi-mcp");
        }
    }
    PathBuf::from("/tmp/openmidi-mcp")
}

fn resolve_data_dir(configured: &str) -> (PathBuf, &'static str) {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        return (PathBuf::from(trimmed), "OPENMIDI_DATA_DIR");
    }
    if let Ok(env_dir) = std::env::var("OPENMIDI_DATA_DIR") {
        let env_trimmed = env_dir.trim();
        if !env_trimmed.is_empty() {
            return (PathBuf::from(env_trimmed), "OPENMIDI_DATA_DIR");
        }
    }
    let local = PathBuf::from("data");
    if local.join("all.json").is_file() {
        return (local, "./data");
    }
    (default_cache_dir(), "cache")
}

fn fetch_url(url: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("error: failed to fetch {url}: {e}"))?;
    resp.into_string()
        .map_err(|e| format!("error: failed to read response from {url}: {e}"))
}

fn download_into(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("error: cannot create data directory {}: {e}", dir.display()))?;
    let mapping = fetch_url(&format!("{UPSTREAM_RAW_BASE}/mapping.json"))?;
    let all = fetch_url(&format!("{UPSTREAM_RAW_BASE}/all.json"))?;
    // Validate JSON before overwriting local files
    let _: Value = serde_json::from_str(&mapping)
        .map_err(|e| format!("error: upstream mapping.json is not valid JSON: {e}"))?;
    let _: Value = serde_json::from_str(&all)
        .map_err(|e| format!("error: upstream all.json is not valid JSON: {e}"))?;
    fs::write(dir.join("mapping.json"), mapping)
        .map_err(|e| format!("error: failed writing mapping.json: {e}"))?;
    fs::write(dir.join("all.json"), all)
        .map_err(|e| format!("error: failed writing all.json: {e}"))?;
    Ok(())
}

fn load_db(configured_dir: &str) -> Result<Arc<Database>, String> {
    let (dir, source) = resolve_data_dir(configured_dir);
    let all_path = dir.join("all.json");

    if !all_path.is_file() {
        if source == "OPENMIDI_DATA_DIR" {
            return Err(format!(
                "error: OPENMIDI_DATA_DIR ({}) does not contain all.json (run sync_database or fetch-data)",
                dir.display()
            ));
        }
        download_into(&dir)?;
    }

    let mtime = fs::metadata(&all_path).and_then(|m| m.modified()).ok();
    if let Ok(guard) = cache().read() {
        if let Some(slot) = guard.as_ref() {
            if slot.dir == dir && slot.mtime == mtime {
                return Ok(Arc::clone(&slot.db));
            }
        }
    }

    let all_text = fs::read_to_string(&all_path)
        .map_err(|e| format!("error: cannot read {}: {e}", all_path.display()))?;
    let map_text = fs::read_to_string(dir.join("mapping.json")).ok();
    let db = Arc::new(parse_database(
        dir.clone(),
        source.to_string(),
        map_text.as_deref(),
        &all_text,
    )?);

    if let Ok(mut guard) = cache().write() {
        *guard = Some(CacheSlot {
            dir,
            mtime,
            db: Arc::clone(&db),
        });
    }
    Ok(db)
}

fn matches_brand(dev: &Device, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let qn = norm(q);
    let ql = q.to_ascii_lowercase();
    dev.brand.eq_ignore_ascii_case(q)
        || dev.brand_name.eq_ignore_ascii_case(q)
        || norm(&dev.brand) == qn
        || norm(&dev.brand_name) == qn
        || dev.brand.to_ascii_lowercase().contains(&ql)
        || dev.brand_name.to_ascii_lowercase().contains(&ql)
}

fn matches_model(dev: &Device, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let qn = norm(q);
    let ql = q.to_ascii_lowercase();
    dev.model.eq_ignore_ascii_case(q)
        || dev.model_name.eq_ignore_ascii_case(q)
        || norm(&dev.model) == qn
        || norm(&dev.model_name) == qn
        || dev.model.to_ascii_lowercase().contains(&ql)
        || dev.model_name.to_ascii_lowercase().contains(&ql)
}

fn find_device<'a>(db: &'a Database, brand: &str, model: &str) -> Result<&'a Device, String> {
    let bn = norm(brand);
    let mn = norm(model);

    // 1. Exact slug or normalized brand + model match
    if let Some(d) = db.devices.iter().find(|d| {
        (norm(&d.brand) == bn || norm(&d.brand_name) == bn)
            && (norm(&d.model) == mn || norm(&d.model_name) == mn)
    }) {
        return Ok(d);
    }

    // 2. Fallback to substring match
    let candidates: Vec<&Device> = db
        .devices
        .iter()
        .filter(|d| matches_brand(d, brand) && matches_model(d, model))
        .collect();
    if candidates.len() == 1 {
        return Ok(candidates[0]);
    }
    if candidates.len() > 1 {
        let names: Vec<String> = candidates
            .iter()
            .take(5)
            .map(|d| format!("{}/{} ({} {})", d.brand, d.model, d.brand_name, d.model_name))
            .collect();
        return Err(format!(
            "error: ambiguous device '{brand}/{model}'; matches: {}",
            names.join(", ")
        ));
    }
    Err(format!(
        "error: device '{brand}/{model}' not found in OpenMIDI (try search_devices)"
    ))
}

fn parse_opt_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub fn database_stats(data_dir: &str) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    json!({
        "data_dir": db.data_dir.display().to_string(),
        "source": db.source,
        "brands": db.brands.len(),
        "devices": db.devices.len(),
        "total_ccs": db.total_ccs,
    })
    .to_string()
}

pub fn sync_database(data_dir: &str, force: bool) -> String {
    let (dir, source) = resolve_data_dir(data_dir);
    let all_path = dir.join("all.json");
    let downloaded = if force || !all_path.is_file() {
        if let Err(e) = download_into(&dir) {
            return e;
        }
        true
    } else {
        false
    };
    // Clear cache so load_db reads fresh files
    if let Ok(mut guard) = cache().write() {
        *guard = None;
    }
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    json!({
        "synced": downloaded,
        "data_dir": db.data_dir.display().to_string(),
        "source": source,
        "brands": db.brands.len(),
        "devices": db.devices.len(),
        "total_ccs": db.total_ccs,
    })
    .to_string()
}

pub fn list_brands(data_dir: &str, query: &str, limit: i64) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let ql = query.trim().to_ascii_lowercase();
    let max = limit.clamp(1, 500) as usize;
    let items: Vec<&BrandSummary> = db
        .brands
        .iter()
        .filter(|b| {
            ql.is_empty()
                || b.name.to_ascii_lowercase().contains(&ql)
                || b.brand.to_ascii_lowercase().contains(&ql)
        })
        .take(max)
        .collect();
    json!({
        "total_brands": db.brands.len(),
        "returned": items.len(),
        "brands": items,
    })
    .to_string()
}

pub fn search_devices(
    data_dir: &str,
    query: &str,
    brand: &str,
    midi_in: &str,
    midi_clock: &str,
    midi_thru: &str,
    limit: i64,
) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let in_filter = midi_in.trim().to_ascii_lowercase();
    let clock_filter = parse_opt_bool(midi_clock);
    let thru_filter = parse_opt_bool(midi_thru);
    let max = limit.clamp(1, 200) as usize;

    let mut matches = Vec::new();
    for dev in &db.devices {
        if !matches_brand(dev, brand) {
            continue;
        }
        if let Some(want_clock) = clock_filter {
            if dev.midi_clock != Some(want_clock) {
                continue;
            }
        }
        if let Some(want_thru) = thru_filter {
            if dev.midi_thru != Some(want_thru) {
                continue;
            }
        }
        if !in_filter.is_empty() {
            let ports_joined = dev.midi_in.join(" ").to_ascii_lowercase();
            if !ports_joined.contains(&in_filter) {
                continue;
            }
        }
        if !terms.is_empty() {
            let hay = format!(
                "{} {} {} {} {}",
                dev.brand, dev.brand_name, dev.model, dev.model_name, dev.device_type
            )
            .to_ascii_lowercase();
            if !terms.iter().all(|t| hay.contains(t)) {
                continue;
            }
        }
        matches.push(json!({
            "brand": dev.brand,
            "brand_name": dev.brand_name,
            "model": dev.model,
            "model_name": dev.model_name,
            "device_type": dev.device_type,
            "midi_in": dev.midi_in,
            "midi_clock": dev.midi_clock,
            "midi_thru": dev.midi_thru,
            "cc_count": dev.cc.len(),
        }));
        if matches.len() >= max {
            break;
        }
    }

    json!({
        "returned": matches.len(),
        "devices": matches,
    })
    .to_string()
}

pub fn get_device(data_dir: &str, brand: &str, model: &str, include_cc: bool) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let dev = match find_device(&db, brand, model) {
        Ok(d) => d,
        Err(e) => return e,
    };
    if include_cc {
        serde_json::to_string(dev).unwrap_or_else(|e| format!("error: serialize failed: {e}"))
    } else {
        json!({
            "brand": dev.brand,
            "brand_name": dev.brand_name,
            "model": dev.model,
            "model_name": dev.model_name,
            "device_type": dev.device_type,
            "url": dev.url,
            "midi_in": dev.midi_in,
            "midi_out": dev.midi_out,
            "midi_thru": dev.midi_thru,
            "midi_clock": dev.midi_clock,
            "phantom_power": dev.phantom_power,
            "midi_channel_instructions": dev.midi_channel_instructions,
            "midi_mapping": dev.midi_mapping,
            "pc_description": dev.pc_description,
            "instructions": dev.instructions,
            "cc_count": dev.cc.len(),
        })
        .to_string()
    }
}

pub fn find_cc(
    data_dir: &str,
    query: &str,
    brand: &str,
    model: &str,
    cc_type: &str,
    limit: i64,
) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let q_trim = query.trim();
    let numeric_cc = q_trim.parse::<i64>().ok();
    let terms: Vec<String> = q_trim
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let type_filter = cc_type.trim().to_ascii_lowercase();
    let max = limit.clamp(1, 200) as usize;

    let mut hits = Vec::new();
    for dev in &db.devices {
        if !matches_brand(dev, brand) || !matches_model(dev, model) {
            continue;
        }
        for cc in &dev.cc {
            if !type_filter.is_empty() && cc.cc_type.to_ascii_lowercase() != type_filter {
                continue;
            }
            let matched = if let Some(num) = numeric_cc {
                cc.cc == num
            } else {
                let hay = format!("{} {}", cc.name, cc.description).to_ascii_lowercase();
                terms.iter().all(|t| hay.contains(t))
            };
            if !matched {
                continue;
            }
            hits.push(json!({
                "brand": dev.brand,
                "brand_name": dev.brand_name,
                "model": dev.model,
                "model_name": dev.model_name,
                "name": cc.name,
                "cc": cc.cc,
                "min": cc.min,
                "max": cc.max,
                "type": cc.cc_type,
                "description": cc.description,
            }));
            if hits.len() >= max {
                return json!({
                    "returned": hits.len(),
                    "truncated": true,
                    "matches": hits,
                })
                .to_string();
            }
        }
    }

    json!({
        "returned": hits.len(),
        "truncated": false,
        "matches": hits,
    })
    .to_string()
}

pub fn resolve_cc_spec(
    data_dir: &str,
    brand: &str,
    model: &str,
    function: &str,
    channel: i64,
    value: i64,
    mode: &str,
) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let dev = match find_device(&db, brand, model) {
        Ok(d) => d,
        Err(e) => return e,
    };

    let fn_norm = norm(function);
    let fn_lower = function.trim().to_ascii_lowercase();
    let terms: Vec<String> = fn_lower
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();

    // Rank: 1) exact normalized name, 2) name starts_with, 3) name contains all terms, 4) name+desc contains all terms
    let picked = dev
        .cc
        .iter()
        .find(|c| norm(&c.name) == fn_norm)
        .or_else(|| {
            dev.cc
                .iter()
                .find(|c| c.name.to_ascii_lowercase().starts_with(&fn_lower))
        })
        .or_else(|| {
            dev.cc.iter().find(|c| {
                let nl = c.name.to_ascii_lowercase();
                terms.iter().all(|t| nl.contains(t))
            })
        })
        .or_else(|| {
            dev.cc.iter().find(|c| {
                let hay = format!("{} {}", c.name, c.description).to_ascii_lowercase();
                terms.iter().all(|t| hay.contains(t))
            })
        });

    let Some(cc) = picked else {
        return format!(
            "error: no CC matching '{}' on {} {} (try get_device or find_cc)",
            function, dev.brand_name, dev.model_name
        );
    };

    if mode == "exp" {
        let spec = format!("cc:{channel}:{}:{}:{}", cc.cc, cc.min, cc.max);
        return json!({
            "spec": spec,
            "mode": "exp",
            "brand": dev.brand,
            "model": dev.model,
            "device": format!("{} {}", dev.brand_name, dev.model_name),
            "function": cc.name,
            "channel": channel,
            "cc": cc.cc,
            "min": cc.min,
            "max": cc.max,
            "type": cc.cc_type,
            "description": cc.description,
        })
        .to_string();
    }

    let resolved_value = if value < 0 { cc.max } else { value };
    let lo = cc.min.min(cc.max);
    let hi = cc.min.max(cc.max);
    if resolved_value < lo || resolved_value > hi {
        return format!(
            "error: value {} is outside documented range {}..={} for '{}' (CC {}) on {} {}",
            resolved_value, lo, hi, cc.name, cc.cc, dev.brand_name, dev.model_name
        );
    }

    let spec = format!("cc:{channel}:{}:{resolved_value}", cc.cc);
    json!({
        "spec": spec,
        "mode": "cc",
        "brand": dev.brand,
        "model": dev.model,
        "device": format!("{} {}", dev.brand_name, dev.model_name),
        "function": cc.name,
        "channel": channel,
        "cc": cc.cc,
        "value": resolved_value,
        "min": cc.min,
        "max": cc.max,
        "type": cc.cc_type,
        "description": cc.description,
    })
    .to_string()
}

pub fn complete_brands(data_dir: &str, typed: &str) -> Vec<String> {
    let Ok(db) = load_db(data_dir) else {
        return Vec::new();
    };
    let prefix = typed.to_ascii_lowercase();
    db.brands
        .iter()
        .map(|b| b.brand.clone())
        .filter(|b| b.to_ascii_lowercase().starts_with(&prefix))
        .take(50)
        .collect()
}

pub fn complete_models(data_dir: &str, typed: &str) -> Vec<String> {
    let Ok(db) = load_db(data_dir) else {
        return Vec::new();
    };
    let prefix = typed.to_ascii_lowercase();
    let mut out: Vec<String> = db
        .devices
        .iter()
        .map(|d| d.model.clone())
        .filter(|m| m.to_ascii_lowercase().starts_with(&prefix))
        .collect();
    out.sort();
    out.dedup();
    out.truncate(50);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mapping() -> &'static str {
        r#"{
          "brands": [
            { "name": "Meris", "value": "meris", "models": [{ "name": "Mercury 7", "value": "mercury7" }] },
            { "name": "Strymon", "value": "strymon", "models": [{ "name": "Mobius", "value": "mobius" }] }
          ]
        }"#
    }

    fn sample_all() -> &'static str {
        r#"{
          "meris": {
            "mercury7": {
              "midi_in": "TRS",
              "midi_thru": false,
              "midi_clock": false,
              "phantom_power": "None",
              "midi_channel": { "instructions": "Hold left LED switch." },
              "pc": { "description": null },
              "cc": [
                { "name": "Exp Pedal", "value": 4, "description": "", "type": "variable", "min": 0, "max": 127 },
                { "name": "FX Enable", "value": 14, "description": "Engage reverb", "type": "variable", "min": 64, "max": 127 }
              ]
            }
          },
          "strymon": {
            "mobius": {
              "brandName": "Strymon",
              "modelName": "Mobius",
              "device_type": "effect",
              "midi_inputs": [{ "name": "MIDI IN", "type": "5pin" }],
              "midi_thru": "Yes",
              "pc": { "description": "200 presets across 2 banks" },
              "cc": [
                { "name": "MIDI Patch Bank #2", "value": "0", "description": "PRESETS 64A-99B", "type": "group", "min": 1, "max": "1" },
                { "name": "Speed", "value": 17, "description": null, "type": "variable", "min": "0", "max": "127" }
              ]
            }
          }
        }"#
    }

    #[test]
    fn parses_polymorphic_openmidi_fields() {
        let db = parse_database(
            PathBuf::from("mem"),
            "test".to_string(),
            Some(sample_mapping()),
            sample_all(),
        )
        .expect("parse_database");
        assert_eq!(db.brands.len(), 2);
        assert_eq!(db.devices.len(), 2);
        assert_eq!(db.total_ccs, 4);

        let mobius = find_device(&db, "Strymon", "mobius").expect("mobius");
        assert_eq!(mobius.midi_thru, Some(true));
        assert_eq!(mobius.midi_in, vec!["MIDI IN (5pin)"]);
        assert_eq!(mobius.cc[0].cc, 0);
        assert_eq!(mobius.cc[0].max, 1);
        assert_eq!(mobius.cc[1].max, 127);

        let m7 = find_device(&db, "meris", "Mercury 7").expect("mercury7");
        assert_eq!(m7.midi_thru, Some(false));
        assert_eq!(m7.midi_in, vec!["TRS"]);
    }

    #[test]
    fn resolves_cc_and_exp_specs_and_validates_range() {
        let dir = std::env::temp_dir().join(format!("openmidi_unit_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mapping.json"), sample_mapping()).unwrap();
        fs::write(dir.join("all.json"), sample_all()).unwrap();
        let d = dir.display().to_string();

        let cc_out: Value = serde_json::from_str(&resolve_cc_spec(
            &d, "meris", "mercury7", "FX Enable", 2, -1, "cc",
        ))
        .unwrap();
        assert_eq!(cc_out["spec"], "cc:2:14:127");

        let exp_out: Value = serde_json::from_str(&resolve_cc_spec(
            &d, "meris", "mercury7", "Exp Pedal", 2, -1, "exp",
        ))
        .unwrap();
        assert_eq!(exp_out["spec"], "cc:2:4:0:127");

        let bad = resolve_cc_spec(&d, "meris", "mercury7", "FX Enable", 2, 10, "cc");
        assert!(bad.starts_with("error:"), "expected range error, got {bad}");

        let _ = fs::remove_dir_all(&dir);
    }
}
