#![allow(dead_code)]
//! Screen-reader device descriptions and navigable CC indexes (plain prose & semantic ARIA HTML).

use super::openmidi_a11y_text::{
    clean_prose, filter_ccs, format_cc_spoken, html_escape, spoken_bool, spoken_connector,
};
use super::openmidi_model::{CcEntry, Device};
use super::openmidi_query::find_device;
use super::openmidi_store::load_db;
use std::collections::BTreeMap;

fn render_device_plain(
    dev: &Device,
    detail: &str,
    section: &str,
    cc_filter: &str,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let title = format!("{} {}", dev.brand_name, dev.model_name);
    let filtered_ccs = filter_ccs(dev, cc_filter);

    let want_overview = section == "all" || section == "overview";
    let want_setup = section == "all" || section == "setup";
    let want_pc = section == "all" || section == "pc";
    let want_cc = section == "all" || section == "cc";

    if want_overview {
        let kind = if dev.device_type.is_empty() {
            "MIDI device".to_string()
        } else {
            format!("{} MIDI device", dev.device_type)
        };
        let inputs = if dev.midi_in.is_empty() {
            "unspecified MIDI input".to_string()
        } else {
            dev.midi_in
                .iter()
                .map(|p| spoken_connector(p))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let summary = format!(
            "{title}, {kind}. MIDI input: {inputs}. {} {} {} documented Control Change messages.",
            spoken_bool("MIDI Thru", dev.midi_thru),
            spoken_bool("MIDI Clock", dev.midi_clock),
            dev.cc.len()
        );
        parts.push(summary);

        if detail != "brief" && !dev.midi_out.is_empty() {
            let outs = dev
                .midi_out
                .iter()
                .map(|p| spoken_connector(p))
                .collect::<Vec<_>>()
                .join(", ");
            parts.push(format!("MIDI outputs: {outs}."));
        }
        if detail != "brief"
            && !dev.phantom_power.is_empty()
            && !dev.phantom_power.eq_ignore_ascii_case("none")
            && !dev.phantom_power.eq_ignore_ascii_case("false")
            && !dev.phantom_power.eq_ignore_ascii_case("no")
        {
            parts.push(format!("Phantom power: {}.", dev.phantom_power));
        }
    }

    if want_setup && (detail != "brief" || section == "setup") {
        let steps = clean_prose(&dev.midi_channel_instructions);
        if steps.is_empty() {
            if section == "setup" {
                parts.push(format!(
                    "No MIDI channel setup instructions are documented for {title}."
                ));
            }
        } else {
            let mut block = format!("MIDI channel setup for {title}:");
            for (i, step) in steps.iter().enumerate() {
                block.push_str(&format!("\nStep {}: {step}", i + 1));
            }
            parts.push(block);
        }
        if !dev.midi_mapping.is_empty()
            && !dev.midi_mapping.eq_ignore_ascii_case("no")
            && !dev.midi_mapping.eq_ignore_ascii_case("false")
        {
            parts.push(format!("MIDI mapping notes: {}", dev.midi_mapping));
        }
        if !dev.instructions.is_empty() {
            parts.push(format!("Additional instructions: {}", dev.instructions));
        }
    }

    if want_pc && (detail != "brief" || section == "pc") {
        let lines = clean_prose(&dev.pc_description);
        if lines.is_empty() {
            if section == "pc" {
                parts.push(format!(
                    "No Program Change documentation is recorded for {title}."
                ));
            }
        } else {
            parts.push(format!("Program Change behavior:\n{}", lines.join("\n")));
        }
    }

    if want_cc && (detail != "brief" || section == "cc" || !cc_filter.trim().is_empty()) {
        if filtered_ccs.is_empty() {
            if cc_filter.trim().is_empty() {
                parts.push(format!("No Control Change messages are documented for {title}."));
            } else {
                parts.push(format!(
                    "No Control Change messages matched '{}' on {title}.",
                    cc_filter.trim()
                ));
            }
        } else {
            let cap = if detail == "full" || section == "cc" || !cc_filter.trim().is_empty() {
                filtered_ccs.len()
            } else {
                filtered_ccs.len().min(15)
            };
            let header = if cc_filter.trim().is_empty() {
                format!(
                    "Control Change messages for {title} (showing {cap} of {}):",
                    filtered_ccs.len()
                )
            } else {
                format!(
                    "Control Change messages matching '{}' on {title} ({} found):",
                    cc_filter.trim(),
                    filtered_ccs.len()
                )
            };
            let mut lines = vec![header];
            for (i, cc) in filtered_ccs.iter().take(cap).enumerate() {
                lines.push(format!(
                    "{}. {}",
                    i + 1,
                    format_cc_spoken(cc, detail != "brief")
                ));
            }
            if cap < filtered_ccs.len() {
                lines.push(format!(
                    "{} more Control Change messages omitted. Request detail 'full' or section 'cc', or pass cc_filter to narrow results.",
                    filtered_ccs.len() - cap
                ));
            }
            parts.push(lines.join("\n"));
        }
    }

    parts.join("\n\n")
}

fn render_device_aria_html(
    dev: &Device,
    detail: &str,
    section: &str,
    cc_filter: &str,
) -> String {
    let title = format!("{} {}", dev.brand_name, dev.model_name);
    let filtered_ccs = filter_ccs(dev, cc_filter);

    let want_overview = section == "all" || section == "overview";
    let want_setup = section == "all" || section == "setup";
    let want_pc = section == "all" || section == "pc";
    let want_cc = section == "all" || section == "cc";

    let mut html = String::new();
    html.push_str(&format!(
        "<main aria-labelledby=\"device-heading\">\n<h1 id=\"device-heading\">{}</h1>\n",
        html_escape(&title)
    ));
    html.push_str(&format!(
        "<p role=\"status\" aria-live=\"polite\">{} documented MIDI Control Change messages. {} {}</p>\n",
        dev.cc.len(),
        html_escape(&spoken_bool("MIDI Thru", dev.midi_thru)),
        html_escape(&spoken_bool("MIDI Clock", dev.midi_clock)),
    ));

    if want_overview {
        let inputs = if dev.midi_in.is_empty() {
            "Not specified".to_string()
        } else {
            dev.midi_in
                .iter()
                .map(|p| spoken_connector(p))
                .collect::<Vec<_>>()
                .join(", ")
        };
        html.push_str("<section aria-labelledby=\"overview-heading\">\n<h2 id=\"overview-heading\">Overview</h2>\n<dl>\n");
        html.push_str(&format!(
            "<dt>MIDI Input</dt><dd>{}</dd>\n",
            html_escape(&inputs)
        ));
        if !dev.midi_out.is_empty() {
            let outs = dev
                .midi_out
                .iter()
                .map(|p| spoken_connector(p))
                .collect::<Vec<_>>()
                .join(", ");
            html.push_str(&format!(
                "<dt>MIDI Output</dt><dd>{}</dd>\n",
                html_escape(&outs)
            ));
        }
        html.push_str(&format!(
            "<dt>MIDI Thru</dt><dd>{}</dd>\n",
            html_escape(&spoken_bool("MIDI Thru", dev.midi_thru))
        ));
        html.push_str(&format!(
            "<dt>MIDI Clock</dt><dd>{}</dd>\n",
            html_escape(&spoken_bool("MIDI Clock", dev.midi_clock))
        ));
        html.push_str("</dl>\n</section>\n");
    }

    if want_setup && (detail != "brief" || section == "setup") {
        let steps = clean_prose(&dev.midi_channel_instructions);
        if !steps.is_empty() || section == "setup" {
            html.push_str("<section aria-labelledby=\"setup-heading\">\n<h2 id=\"setup-heading\">MIDI Channel Setup</h2>\n");
            if steps.is_empty() {
                html.push_str("<p>No MIDI channel setup instructions are documented.</p>\n");
            } else {
                html.push_str("<ol>\n");
                for step in &steps {
                    html.push_str(&format!("<li>{}</li>\n", html_escape(step)));
                }
                html.push_str("</ol>\n");
            }
            html.push_str("</section>\n");
        }
    }

    if want_pc && (detail != "brief" || section == "pc") {
        let lines = clean_prose(&dev.pc_description);
        if !lines.is_empty() || section == "pc" {
            html.push_str("<section aria-labelledby=\"pc-heading\">\n<h2 id=\"pc-heading\">Program Change Behavior</h2>\n");
            if lines.is_empty() {
                html.push_str("<p>No Program Change documentation is recorded.</p>\n");
            } else {
                for line in &lines {
                    html.push_str(&format!("<p>{}</p>\n", html_escape(line)));
                }
            }
            html.push_str("</section>\n");
        }
    }

    if want_cc && (detail != "brief" || section == "cc" || !cc_filter.trim().is_empty()) {
        html.push_str("<section aria-labelledby=\"cc-heading\">\n<h2 id=\"cc-heading\">Control Change Messages</h2>\n");
        if filtered_ccs.is_empty() {
            html.push_str("<p>No matching Control Change messages found.</p>\n");
        } else {
            html.push_str(&format!(
                "<table>\n<caption>{} Control Change messages ({} shown)</caption>\n<thead><tr><th scope=\"col\">CC Number</th><th scope=\"col\">Function</th><th scope=\"col\">Range</th><th scope=\"col\">Type</th><th scope=\"col\">Description</th></tr></thead>\n<tbody>\n",
                html_escape(&title),
                filtered_ccs.len()
            ));
            for cc in &filtered_ccs {
                let range_str = if cc.min == cc.max {
                    format!("{}", cc.min)
                } else {
                    format!("{} to {}", cc.min, cc.max)
                };
                html.push_str(&format!(
                    "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    cc.cc,
                    html_escape(&cc.name),
                    range_str,
                    html_escape(&cc.cc_type),
                    html_escape(cc.description.trim()),
                ));
            }
            html.push_str("</tbody>\n</table>\n");
        }
        html.push_str("</section>\n");
    }

    html.push_str("</main>\n");
    html
}

pub fn describe_device_accessible(
    data_dir: &str,
    brand: &str,
    model: &str,
    detail: &str,
    section: &str,
    cc_filter: &str,
    format: &str,
) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let dev = match find_device(&db, brand, model) {
        Ok(d) => d,
        Err(e) => return e,
    };
    if format.eq_ignore_ascii_case("aria_html") {
        render_device_aria_html(dev, detail, section, cc_filter)
    } else {
        render_device_plain(dev, detail, section, cc_filter)
    }
}

pub fn screen_reader_cc_index(
    data_dir: &str,
    brand: &str,
    model: &str,
    group_by: &str,
    query: &str,
    format: &str,
) -> String {
    let db = match load_db(data_dir) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let dev = match find_device(&db, brand, model) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let title = format!("{} {}", dev.brand_name, dev.model_name);
    let mut ccs = filter_ccs(dev, query);
    if ccs.is_empty() {
        return format!("No Control Change messages matched on {title}.");
    }
    ccs.sort_by(|a, b| a.cc.cmp(&b.cc).then_with(|| a.min.cmp(&b.min)));

    if format.eq_ignore_ascii_case("aria_html") {
        let mut html = String::new();
        html.push_str(&format!(
            "<section aria-labelledby=\"cc-index-heading\">\n<h1 id=\"cc-index-heading\">{} MIDI CC Index</h1>\n<p role=\"status\" aria-live=\"polite\">{} Control Change entries.</p>\n",
            html_escape(&title),
            ccs.len()
        ));
        if group_by == "type" {
            let mut grouped: BTreeMap<String, Vec<&CcEntry>> = BTreeMap::new();
            for cc in &ccs {
                let k = if cc.cc_type.is_empty() {
                    "General".to_string()
                } else {
                    cc.cc_type.clone()
                };
                grouped.entry(k).or_default().push(*cc);
            }
            for (idx, (grp, items)) in grouped.iter().enumerate() {
                html.push_str(&format!(
                    "<h2 id=\"grp-{idx}\">{} ({})</h2>\n<ul>\n",
                    html_escape(grp),
                    items.len()
                ));
                for cc in items {
                    html.push_str(&format!(
                        "<li>{}</li>\n",
                        html_escape(&format_cc_spoken(cc, true))
                    ));
                }
                html.push_str("</ul>\n");
            }
        } else {
            html.push_str("<ol>\n");
            for cc in &ccs {
                html.push_str(&format!(
                    "<li>{}</li>\n",
                    html_escape(&format_cc_spoken(cc, true))
                ));
            }
            html.push_str("</ol>\n");
        }
        html.push_str("</section>\n");
        return html;
    }

    let mut out = Vec::new();
    out.push(format!(
        "{title} has {} matching Control Change messages.",
        ccs.len()
    ));

    if group_by == "type" {
        let mut grouped: BTreeMap<String, Vec<&CcEntry>> = BTreeMap::new();
        for cc in &ccs {
            let k = if cc.cc_type.is_empty() {
                "General".to_string()
            } else {
                cc.cc_type.clone()
            };
            grouped.entry(k).or_default().push(*cc);
        }
        for (grp, items) in grouped {
            let mut section = vec![format!("Group: {grp}, {} controls.", items.len())];
            for (i, cc) in items.iter().enumerate() {
                section.push(format!("{}. {}", i + 1, format_cc_spoken(cc, true)));
            }
            out.push(section.join("\n"));
        }
    } else {
        let mut lines = Vec::new();
        for (i, cc) in ccs.iter().enumerate() {
            lines.push(format!("{}. {}", i + 1, format_cc_spoken(cc, true)));
        }
        out.push(lines.join("\n"));
    }

    out.join("\n\n")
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
          "midi_thru": false,
          "midi_clock": false,
          "midi_channel": { "instructions": "Hold left LED switch.\nTurn Pitch Vector knob." },
          "pc": { "description": "PC 0 to 15 recalls presets 1 to 16." },
          "cc": [
            { "name": "Exp Pedal", "value": 4, "description": "Sweeps heel to toe", "type": "variable", "min": 0, "max": 127 },
            { "name": "FX Bypass", "value": 14, "description": "Bypass reverb", "type": "variable", "min": 0, "max": 63 },
            { "name": "FX Enable", "value": 14, "description": "Engage reverb", "type": "variable", "min": 64, "max": 127 }
          ]
        }
      }
    }"#;

    #[test]
    fn renders_plain_aria_html_and_cc_index() {
        let dir = std::env::temp_dir().join(format!("openmidi_a11y_doc_unit_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mapping.json"), SAMPLE_MAPPING).unwrap();
        fs::write(dir.join("all.json"), SAMPLE_ALL).unwrap();
        let d = dir.display().to_string();

        let plain = describe_device_accessible(&d, "meris", "mercury7", "standard", "all", "", "plain");
        assert!(plain.contains("Meris Mercury 7"));
        assert!(plain.contains("quarter-inch TRS"));
        assert!(plain.contains("Step 1: Hold left LED switch."));
        assert!(!plain.contains('|'), "plain screen-reader output must not contain pipe tables");

        let html = describe_device_accessible(&d, "meris", "mercury7", "full", "all", "", "aria_html");
        assert!(html.contains("<main aria-labelledby=\"device-heading\">"));
        assert!(html.contains("aria-live=\"polite\""));
        assert!(html.contains("<caption>Meris Mercury 7 Control Change messages"));
        assert!(html.contains("<th scope=\"col\">CC Number</th>"));

        let idx = screen_reader_cc_index(&d, "meris", "mercury7", "type", "", "plain");
        assert!(idx.contains("Group: variable, 3 controls."));

        let _ = fs::remove_dir_all(&dir);
    }
}
