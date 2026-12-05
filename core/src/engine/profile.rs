//! profiles.json model + parser.
//!
//! Responsibility: parse + shape validation of the profile pack.
//! Non-goals: value validation (`validate.rs`), plan building (`plan.rs`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub desc: String,
    /// One-line row subtitle (data-driven; UI must not duplicate it).
    #[serde(default)]
    pub short: String,
    /// Hidden from the home cards (e.g. screen-off `sleep`).
    #[serde(default)]
    pub hidden: bool,
    pub params: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesFile {
    pub schema: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub rom: String,
    pub profiles: Vec<Profile>,
}

pub fn parse_profiles(json: &str) -> Result<ProfilesFile, String> {
    let file: ProfilesFile =
        serde_json::from_str(json).map_err(|e| format!("profiles.json: {e}"))?;
    if file.schema != 1 {
        return Err(format!("unsupported profiles schema {}", file.schema));
    }
    if file.profiles.is_empty() {
        return Err("profiles.json has no profiles".into());
    }
    let mut ids = std::collections::HashSet::new();
    for p in &file.profiles {
        if p.id.is_empty() || p.params.is_empty() {
            return Err(format!("profile '{}' is empty", p.id));
        }
        if !ids.insert(p.id.as_str()) {
            return Err(format!("duplicate profile id '{}'", p.id));
        }
        // A cap without a floor would inherit the previous profile's floor
        // (or MIUI's), so the "lowest frequency when idle" promise would be
        // silently lost on a profile switch. Require the pair per policy.
        for scope in ["policy0", "policy6"] {
            let max_key = format!("{scope}.scaling_max_freq");
            let min_key = format!("{scope}.scaling_min_freq");
            if p.params.contains_key(&max_key) && !p.params.contains_key(&min_key) {
                return Err(format!(
                    "profile '{}' sets {max_key} without {min_key} (per-policy floor required)",
                    p.id
                ));
            }
        }
    }
    Ok(file)
}

#[cfg(test)]
mod tests;
