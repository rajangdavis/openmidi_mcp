#![allow(dead_code)]
//! MIDI CC and expression spec resolver with documented-range validation.

use super::openmidi_model::norm;
use super::openmidi_query::find_device;
use super::openmidi_store::load_db;
use serde_json::json;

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

    // Rank: 1) exact normalized name, 2) name prefix, 3) name contains all terms, 4) name+desc contains all terms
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;

    const SAMPLE_MAPPING: &str = r#"{
      "brands": [
        { "name": "Meris", "value": "meris", "models": [{ "name": "Mercury 7", "value": "mercury7" }] }
      ]
    }"#;

    const SAMPLE_ALL: &str = r#"{
      "meris": {
        "mercury7": {
          "midi_in": "TRS",
          "cc": [
            { "name": "Exp Pedal", "value": 4, "description": "", "type": "variable", "min": 0, "max": 127 },
            { "name": "FX Enable", "value": 14, "description": "Engage reverb", "type": "variable", "min": 64, "max": 127 }
          ]
        }
      }
    }"#;

    #[test]
    fn resolves_cc_and_exp_specs_and_validates_range() {
        let dir = std::env::temp_dir().join(format!("openmidi_spec_unit_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mapping.json"), SAMPLE_MAPPING).unwrap();
        fs::write(dir.join("all.json"), SAMPLE_ALL).unwrap();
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
