#![allow(dead_code)]
//! OpenMIDI brand/device/CC search, lookup, and MCP resource completions.

use super::openmidi_model::{norm, BrandSummary, Database, Device};
use super::openmidi_store::load_db;
use serde_json::json;

pub fn matches_brand(dev: &Device, query: &str) -> bool {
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

pub fn matches_model(dev: &Device, query: &str) -> bool {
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

pub fn find_device<'a>(db: &'a Database, brand: &str, model: &str) -> Result<&'a Device, String> {
    let bn = norm(brand);
    let mn = norm(model);

    if let Some(d) = db.devices.iter().find(|d| {
        (norm(&d.brand) == bn || norm(&d.brand_name) == bn)
            && (norm(&d.model) == mn || norm(&d.model_name) == mn)
    }) {
        return Ok(d);
    }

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
