#![allow(dead_code)]
//! Spoken screen-reader announcements for compact MIDI specs cross-checked against OpenMIDI.

use super::openmidi_a11y_text::clean_prose;
use super::openmidi_model::CcEntry;
use super::openmidi_query::find_device;
use super::openmidi_store::load_db;

pub fn announce_midi_spec(
    data_dir: &str,
    spec: &str,
    brand: &str,
    model: &str,
    verbosity: &str,
) -> String {
    let trimmed = spec.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.is_empty() {
        return "error: spec must not be empty".to_string();
    }

    let dev_opt = if !brand.trim().is_empty() && !model.trim().is_empty() {
        match load_db(data_dir).and_then(|db| find_device(&db, brand, model).cloned()) {
            Ok(d) => Some(d),
            Err(e) => return e,
        }
    } else {
        None
    };

    let dev_prefix = dev_opt
        .as_ref()
        .map(|d| format!("{} {}", d.brand_name, d.model_name))
        .unwrap_or_default();

    match parts[0].to_ascii_lowercase().as_str() {
        "pc" if parts.len() == 3 => {
            let Ok(ch) = parts[1].parse::<i64>() else {
                return format!("error: invalid channel in '{trimmed}'");
            };
            let Ok(prog) = parts[2].parse::<i64>() else {
                return format!("error: invalid program number in '{trimmed}'");
            };
            if !(1..=16).contains(&ch) || !(0..=127).contains(&prog) {
                return format!("error: out-of-range channel or program in '{trimmed}'");
            }
            let target = if dev_prefix.is_empty() {
                format!("Channel {ch}")
            } else {
                format!("Channel {ch}, {dev_prefix}")
            };
            if verbosity == "terse" {
                format!("{target}: Program {prog}.")
            } else {
                let mut msg = format!("{target}: Program Change {prog}.");
                if verbosity == "detailed" {
                    if let Some(ref d) = dev_opt {
                        if let Some(first_line) = clean_prose(&d.pc_description).first() {
                            msg.push_str(&format!(" Note: {first_line}"));
                        }
                    }
                }
                msg
            }
        }
        "cc" if parts.len() == 4 => {
            let Ok(ch) = parts[1].parse::<i64>() else {
                return format!("error: invalid channel in '{trimmed}'");
            };
            let Ok(cc_num) = parts[2].parse::<i64>() else {
                return format!("error: invalid CC number in '{trimmed}'");
            };
            let Ok(val) = parts[3].parse::<i64>() else {
                return format!("error: invalid CC value in '{trimmed}'");
            };
            if !(1..=16).contains(&ch) || !(0..=127).contains(&cc_num) || !(0..=127).contains(&val) {
                return format!("error: out-of-range channel, CC, or value in '{trimmed}'");
            }
            let target = if dev_prefix.is_empty() {
                format!("Channel {ch}")
            } else {
                format!("Channel {ch}, {dev_prefix}")
            };

            let Some(ref dev) = dev_opt else {
                return if verbosity == "terse" {
                    format!("{target}: CC {cc_num} set to {val}.")
                } else {
                    format!("{target}: Control Change {cc_num} set to value {val}.")
                };
            };

            let matching: Vec<&CcEntry> = dev.cc.iter().filter(|c| c.cc == cc_num).collect();
            if matching.is_empty() {
                return format!(
                    "{target}: CC {cc_num} set to {val}. Warning: CC {cc_num} is not documented in OpenMIDI for {dev_prefix}."
                );
            }

            let in_range = matching.iter().copied().find(|c| {
                let lo = c.min.min(c.max);
                let hi = c.min.max(c.max);
                val >= lo && val <= hi
            });

            if let Some(entry) = in_range {
                let lo = entry.min.min(entry.max);
                let hi = entry.min.max(entry.max);
                if verbosity == "terse" {
                    format!("{target}: {}, CC {cc_num} at {val}.", entry.name)
                } else {
                    let pos = if lo == hi {
                        format!("exact value {val}")
                    } else if val == lo {
                        format!("minimum of range {lo} to {hi}")
                    } else if val == hi {
                        format!("maximum of range {lo} to {hi}")
                    } else {
                        format!("within range {lo} to {hi}")
                    };
                    let mut msg = format!(
                        "{target}: {}, CC {cc_num} set to {val} ({pos}).",
                        entry.name
                    );
                    if verbosity == "detailed" && !entry.description.trim().is_empty() {
                        msg.push_str(&format!(" {}", entry.description.trim()));
                    }
                    msg
                }
            } else {
                let first = matching[0];
                let lo = first.min.min(first.max);
                let hi = first.min.max(first.max);
                format!(
                    "{target}: {}, CC {cc_num} set to {val}. Warning: value {val} is outside documented range {lo} to {hi}.",
                    first.name
                )
            }
        }
        "cc" if parts.len() == 5 => {
            let Ok(ch) = parts[1].parse::<i64>() else {
                return format!("error: invalid channel in '{trimmed}'");
            };
            let Ok(cc_num) = parts[2].parse::<i64>() else {
                return format!("error: invalid CC number in '{trimmed}'");
            };
            let Ok(min_v) = parts[3].parse::<i64>() else {
                return format!("error: invalid min value in '{trimmed}'");
            };
            let Ok(max_v) = parts[4].parse::<i64>() else {
                return format!("error: invalid max value in '{trimmed}'");
            };
            if !(1..=16).contains(&ch)
                || !(0..=127).contains(&cc_num)
                || !(0..=127).contains(&min_v)
                || !(0..=127).contains(&max_v)
            {
                return format!("error: out-of-range expression values in '{trimmed}'");
            }
            let target = if dev_prefix.is_empty() {
                format!("Channel {ch}")
            } else {
                format!("Channel {ch}, {dev_prefix}")
            };
            if let Some(ref dev) = dev_opt {
                if let Some(entry) = dev.cc.iter().find(|c| c.cc == cc_num) {
                    if verbosity == "terse" {
                        return format!(
                            "{target}: Expression {}, CC {cc_num}, {min_v} to {max_v}.",
                            entry.name
                        );
                    }
                    return format!(
                        "{target}: Expression pedal controlling {}, CC {cc_num}, sweeping from {min_v} at heel to {max_v} at toe.",
                        entry.name
                    );
                }
                return format!(
                    "{target}: Expression pedal on CC {cc_num}, sweeping from {min_v} to {max_v}. Warning: CC {cc_num} is not documented in OpenMIDI for {dev_prefix}."
                );
            }
            format!(
                "{target}: Expression pedal on CC {cc_num}, sweeping from {min_v} at heel to {max_v} at toe."
            )
        }
        _ => format!(
            "error: unsupported spec '{trimmed}'; expected 'cc:<ch>:<cc>:<val>', 'cc:<ch>:<cc>:<min>:<max>', or 'pc:<ch>:<prog>'"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            { "name": "Exp Pedal", "value": 4, "description": "Sweeps heel to toe", "type": "variable", "min": 0, "max": 127 },
            { "name": "FX Bypass", "value": 14, "description": "Bypass reverb", "type": "variable", "min": 0, "max": 63 },
            { "name": "FX Enable", "value": 14, "description": "Engage reverb", "type": "variable", "min": 64, "max": 127 }
          ]
        }
      }
    }"#;

    #[test]
    fn announces_cc_bypass_enable_and_expression_specs() {
        let dir = std::env::temp_dir().join(format!("openmidi_a11y_ann_unit_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mapping.json"), SAMPLE_MAPPING).unwrap();
        fs::write(dir.join("all.json"), SAMPLE_ALL).unwrap();
        let d = dir.display().to_string();

        let enable = announce_midi_spec(&d, "cc:2:14:127", "meris", "mercury7", "normal");
        assert!(enable.contains("FX Enable"));
        assert!(enable.contains("maximum of range 64 to 127"));

        let bypass = announce_midi_spec(&d, "cc:2:14:10", "meris", "mercury7", "normal");
        assert!(bypass.contains("FX Bypass"));
        assert!(bypass.contains("within range 0 to 63"));

        let exp = announce_midi_spec(&d, "cc:2:4:0:127", "meris", "mercury7", "normal");
        assert!(exp.contains("Expression pedal controlling Exp Pedal"));

        let warn = announce_midi_spec(&d, "cc:2:99:127", "meris", "mercury7", "normal");
        assert!(warn.contains("Warning: CC 99 is not documented"));

        let _ = fs::remove_dir_all(&dir);
    }
}
