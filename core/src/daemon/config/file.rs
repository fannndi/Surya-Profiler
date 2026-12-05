//! Cached `config.json` reader with mtime/size change detection.

use super::{DaemonConfig, SCHEMA};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Cached config file with change detection.
pub struct ConfigFile {
    path: PathBuf,
    cached: DaemonConfig,
    stamp: Option<SystemTime>,
    len: u64,
}

impl ConfigFile {
    /// Loads the file; on any failure returns defaults + the error reason.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<DaemonConfig>(&raw) {
                Ok(cfg) if cfg.schema <= SCHEMA => (
                    ConfigFile {
                        path: path.to_path_buf(),
                        cached: cfg,
                        stamp: mtime(path),
                        len: raw.len() as u64,
                    },
                    None,
                ),
                Ok(cfg) => (
                    ConfigFile {
                        path: path.to_path_buf(),
                        cached: DaemonConfig::fail_closed(),
                        stamp: mtime(path),
                        len: raw.len() as u64,
                    },
                    Some(format!(
                        "config schema {} is newer than {SCHEMA}",
                        cfg.schema
                    )),
                ),
                Err(e) => (
                    ConfigFile {
                        path: path.to_path_buf(),
                        cached: DaemonConfig::fail_closed(),
                        stamp: mtime(path),
                        len: raw.len() as u64,
                    },
                    Some(format!("config parse: {e}")),
                ),
            },
            Err(e) => (
                ConfigFile {
                    path: path.to_path_buf(),
                    cached: DaemonConfig::fail_closed(),
                    stamp: None,
                    len: 0,
                },
                Some(format!("config read: {e}")),
            ),
        }
    }

    pub fn get(&self) -> &DaemonConfig {
        &self.cached
    }

    /// True (and reload) when the file's mtime/size changed since last read.
    pub fn reload_if_changed(&mut self) -> bool {
        let stamp = mtime(&self.path);
        if stamp == self.stamp && stamp.is_none() {
            return false; // file still absent
        }
        let len = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if stamp == self.stamp && len == self.len {
            return false;
        }
        self.reload()
    }

    /// Unconditional reload — used by the explicit `config_changed` hint so
    /// a write can never be missed by mtime granularity. A parse failure
    /// keeps the previous good config (reported, never fatal).
    pub fn reload(&mut self) -> bool {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return false; // transient (mid-rename) — retry next tick
        };
        match serde_json::from_str::<DaemonConfig>(&raw) {
            Ok(cfg) if cfg.schema <= SCHEMA => {
                self.cached = cfg;
                self.stamp = mtime(&self.path);
                self.len = raw.len() as u64;
                true
            }
            // Keep the last known-good config on a parse error or a newer
            // schema; never downgrade a future file into today's defaults.
            // Record the rejected file's stamp/size so the 1 s mtime poll
            // does not re-read and re-parse it forever.
            Ok(_) | Err(_) => {
                self.stamp = mtime(&self.path);
                self.len = raw.len() as u64;
                false
            }
        }
    }
}

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}
