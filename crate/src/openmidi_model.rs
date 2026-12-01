#![allow(dead_code)]
//! OpenMIDI data model and polymorphic JSON parser/normalizer.
//!
//! Pure, I/O-free parsing over Morningstar Engineering's `mapping.json` and `all.json`,
//! handling upstream schema variations (numeric or string CC fields, `midi_in` vs
//! `midi_inputs`, `midi_thru` vs `midi-thru`, object or scalar `midi_channel`, etc.).

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct CcEntry {
    pub name: String,
    pub cc: i64,
    pub min: i64,
    pub max: i64,
    #[serde(rename = "type")]
    pub cc_type: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub brand: String,
    pub brand_name: String,
    pub model: String,
    pub model_name: String,
    pub device_type: String,
    pub url: String,
    pub midi_in: Vec<String>,
    pub midi_out: Vec<String>,
    pub midi_thru: Option<bool>,
    pub midi_clock: Option<bool>,
    pub phantom_power: String,
    pub midi_channel_instructions: String,
    pub midi_mapping: String,
    pub pc_description: String,
    pub instructions: String,
    pub cc: Vec<CcEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrandSummary {
    pub brand: String,
    pub name: String,
    pub device_count: usize,
}

#[derive(Debug, Clone)]
pub struct Database {
    pub data_dir: PathBuf,
    pub source: String,
    pub brands: Vec<BrandSummary>,
    pub devices: Vec<Device>,
    pub total_ccs: usize,
}

pub fn norm(s: &str) -> String {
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
            if !(0..=127).contains(&cc_num) {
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

pub fn parse_database(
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

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const SAMPLE_MAPPING: &str = r#"{
      "brands": [
        { "name": "Meris", "value": "meris", "models": [{ "name": "Mercury 7", "value": "mercury7" }] },
        { "name": "Strymon", "value": "strymon", "models": [{ "name": "Mobius", "value": "mobius" }] }
      ]
    }"#;

    pub(crate) const SAMPLE_ALL: &str = r#"{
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
    }"#;

    #[test]
    fn parses_polymorphic_openmidi_fields() {
        let db = parse_database(
            PathBuf::from("mem"),
            "test".to_string(),
            Some(SAMPLE_MAPPING),
            SAMPLE_ALL,
        )
        .expect("parse_database");
        assert_eq!(db.brands.len(), 2);
        assert_eq!(db.devices.len(), 2);
        assert_eq!(db.total_ccs, 4);

        let mobius = db.devices.iter().find(|d| d.model == "mobius").expect("mobius");
        assert_eq!(mobius.midi_thru, Some(true));
        assert_eq!(mobius.midi_in, vec!["MIDI IN (5pin)"]);
        assert_eq!(mobius.cc[0].cc, 0);
        assert_eq!(mobius.cc[0].max, 1);
        assert_eq!(mobius.cc[1].max, 127);

        let m7 = db.devices.iter().find(|d| d.model == "mercury7").expect("mercury7");
        assert_eq!(m7.midi_thru, Some(false));
        assert_eq!(m7.midi_in, vec!["TRS"]);
    }
}
