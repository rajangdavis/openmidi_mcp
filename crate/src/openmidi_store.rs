#![allow(dead_code)]
//! OpenMIDI storage, upstream GitHub sync, and mtime-keyed in-memory cache.
//!
//! Resolves `mapping.json` and `all.json` from:
//! 1. `data_dir` argument or `OPENMIDI_DATA_DIR` environment variable
//! 2. `./data` (when `all.json` exists there)
//! 3. `~/.cache/openmidi-mcp` (auto-downloaded on first query if absent, or refreshed via `sync_database`).

use super::openmidi_model::{parse_database, Database};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const UPSTREAM_RAW_BASE: &str =
    "https://raw.githubusercontent.com/Morningstar-Engineering/openmidi/master/data";

struct CacheSlot {
    dir: PathBuf,
    mtime: Option<SystemTime>,
    db: Arc<Database>,
}

fn cache() -> &'static RwLock<Option<CacheSlot>> {
    static CACHE: OnceLock<RwLock<Option<CacheSlot>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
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

pub fn resolve_data_dir(configured: &str) -> (PathBuf, &'static str) {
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

pub fn load_db(configured_dir: &str) -> Result<Arc<Database>, String> {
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
