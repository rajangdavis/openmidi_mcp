#![allow(dead_code)]
//! Pure speech-formatting and WCAG HTML escaping helpers for OpenMIDI accessibility.

use super::openmidi_model::{CcEntry, Device};

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn spoken_connector(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "trs" {
        return "quarter-inch TRS".to_string();
    }
    if lower == "5pin" || lower == "din5" || lower == "5-pin" {
        return "5-pin DIN MIDI".to_string();
    }
    if lower == "usb" {
        return "USB MIDI".to_string();
    }
    trimmed
        .replace("5pin", "5-pin DIN")
        .replace("DIN5", "5-pin DIN")
        .replace("TRS", "quarter-inch TRS")
}

pub fn spoken_bool(label: &str, val: Option<bool>) -> String {
    match val {
        Some(true) => format!("{label} is supported."),
        Some(false) => format!("{label} is not supported."),
        None => format!("{label} support is not specified."),
    }
}

pub fn clean_prose(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let s = l.trim_start_matches(['-', '*', '\u{2022}']).trim();
            if s.ends_with('.') || s.ends_with('!') || s.ends_with('?') || s.ends_with(':') {
                s.to_string()
            } else {
                format!("{s}.")
            }
        })
        .collect()
}

pub fn format_cc_spoken(cc: &CcEntry, include_desc: bool) -> String {
    let range_phrase = if cc.min == cc.max {
        format!("value {}", cc.min)
    } else {
        format!("values {} to {}", cc.min, cc.max)
    };
    let name = if cc.name.is_empty() {
        format!("Control Change {}", cc.cc)
    } else {
        cc.name.clone()
    };
    let desc = cc.description.trim();
    if include_desc && !desc.is_empty() {
        let ended = if desc.ends_with('.') || desc.ends_with('!') || desc.ends_with('?') {
            desc.to_string()
        } else {
            format!("{desc}.")
        };
        format!("CC {}, {}: {}. {}", cc.cc, name, range_phrase, ended)
    } else {
        format!("CC {}, {}: {}.", cc.cc, name, range_phrase)
    }
}

pub fn filter_ccs<'a>(dev: &'a Device, filter: &str) -> Vec<&'a CcEntry> {
    let terms: Vec<String> = filter
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return dev.cc.iter().collect();
    }
    let numeric = filter.trim().parse::<i64>().ok();
    dev.cc
        .iter()
        .filter(|c| {
            if let Some(n) = numeric {
                return c.cc == n;
            }
            let hay = format!("{} {} {}", c.name, c.description, c.cc_type).to_ascii_lowercase();
            terms.iter().all(|t| hay.contains(t))
        })
        .collect()
}
