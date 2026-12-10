//! Optional system animation-scale hold (Settings.Global).
//!
//! Three Android keys control window/transition/animator speed. This is a
//! captured hold: the user's live values are stored in `animation.json`
//! before the first write and restored on Off / Service OFF / daemon exit.
//! No sysfs node is touched.

use crate::daemon::settings;
use crate::logging::{self, Level};
use serde::{Deserialize, Serialize};

pub(crate) const KEYS: [&str; 3] = [
    "window_animation_scale",
    "transition_animation_scale",
    "animator_duration_scale",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) struct AnimationState {
    /// Applied preset: `75` or `50`; `None` = stock.
    #[serde(default)]
    pub applied: Option<String>,
    /// The user's live values captured before the first write. `None` means
    /// the key was absent (restore with `settings delete`).
    #[serde(default)]
    pub saved: Vec<Option<String>>,
    /// The live values were verified after the last write. Transient: a
    /// release failure clears it so the next sync/release retries.
    #[serde(skip)]
    verified: bool,
}

impl AnimationState {
    pub(crate) fn active(&self) -> bool {
        self.applied.is_some() || !self.saved.is_empty()
    }
}

/// Canonical preset -> Settings value. Unknown/off returns None.
pub(crate) fn preset_value(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "75" | "0.75" => Some("0.75"),
        "50" | "0.5" => Some("0.5"),
        _ => None,
    }
}

pub(crate) fn canonical(raw: &str) -> &'static str {
    match preset_value(raw) {
        Some("0.75") => "75",
        Some("0.5") => "50",
        _ => "off",
    }
}

/// Reconciles the desired preset; true when persisted state changed.
/// The capture is
/// persisted before the first Settings write; a read failure is fatal for
/// this tick (never capture an absent key from a failed `settings get`).
pub(crate) fn sync_with<F>(st: &mut AnimationState, raw: &str, mut persist: F) -> bool
where
    F: FnMut(&AnimationState) -> Result<(), String>,
{
    let desired = canonical(raw);
    if desired == "off" {
        return match release(st) {
            Ok(changed) => changed,
            Err(e) => {
                warn(format!("animation restore failed: {e}"));
                false
            }
        };
    }
    let Some(value) = preset_value(desired) else {
        return false;
    };
    if st.applied.as_deref() == Some(desired) && st.verified {
        return false;
    }
    if st.saved.is_empty() {
        let mut saved = Vec::with_capacity(KEYS.len());
        for key in KEYS {
            match settings::read_strict("global", key) {
                Ok(v) => saved.push(v),
                Err(e) => {
                    warn(format!("animation capture {key} failed: {e}; not applying"));
                    return false;
                }
            }
        }
        st.saved = saved;
        if let Err(e) = persist(st) {
            warn(format!("animation capture persist failed: {e}"));
            st.saved.clear();
            return false;
        }
    }
    let saved = st.saved.clone();
    for key in KEYS {
        if let Err(e) = settings::put_verified("global", key, value) {
            warn(format!("animation {key}={value} failed: {e}"));
            match restore_values(&saved) {
                Ok(()) => {
                    st.saved.clear();
                    st.applied = None;
                    st.verified = false;
                    let _ = persist(st);
                }
                Err(rollback) => {
                    // Keep the restore point: the device is partially
                    // modified, and dropping `saved` would capture the
                    // modified values as the next "original".
                    st.applied = None;
                    st.verified = false;
                    let _ = persist(st);
                    warn(format!("animation rollback failed: {rollback}"));
                }
            }
            return false;
        }
    }
    info(format!("animation scale {value}× (was {:?})", saved));
    st.applied = Some(desired.to_string());
    st.verified = true;
    let _ = persist(st);
    true
}

/// Restores every captured key; a failure keeps the hold for retry.
pub(crate) fn release(st: &mut AnimationState) -> Result<bool, String> {
    if !st.active() {
        return Ok(false);
    }
    // Live-first even after a failed verify/restore or a daemon restart
    // (`verified` is skip-serialized, so a recovered hold is never
    // "verified"): a user change made while the hold was engaged must win
    // over the stale capture.
    if let Some(desired) = st.applied.as_deref().and_then(preset_value) {
        for key in KEYS {
            match settings::read_strict("global", key) {
                Ok(Some(live)) if live == desired => {}
                Ok(_) => {
                    warn("animation scale changed by the user; leaving it".into());
                    st.saved.clear();
                    st.applied = None;
                    st.verified = false;
                    return Ok(true);
                }
                Err(e) => {
                    return Err(format!("animation verify {key}: {e}"));
                }
            }
        }
    }
    let saved = st.saved.clone();
    if let Err(e) = restore_values(&saved) {
        // Keep the capture and force the next sync to retry.
        st.verified = false;
        return Err(e);
    }
    st.saved.clear();
    st.applied = None;
    st.verified = false;
    info("animation scale restored".into());
    Ok(true)
}

fn restore_values(saved: &[Option<String>]) -> Result<(), String> {
    let mut failed = Vec::new();
    for (i, key) in KEYS.iter().enumerate() {
        let want = saved.get(i).cloned().flatten();
        let result = match want.as_deref() {
            Some(v) => settings::put_verified("global", key, v),
            None => settings::delete_verified("global", key),
        };
        if let Err(e) = result {
            failed.push(format!("{key}: {e}"));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("; "))
    }
}

fn info(msg: String) {
    logging::write(Level::Info, "animation", &msg);
}

fn warn(msg: String) {
    logging::write(Level::Warn, "animation", &msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_exact() {
        assert_eq!(canonical("75"), "75");
        assert_eq!(canonical("0.75"), "75");
        assert_eq!(canonical("50"), "50");
        assert_eq!(canonical("0.5"), "50");
        assert_eq!(canonical("off"), "off");
        assert_eq!(canonical("nonsense"), "off");
        assert_eq!(preset_value("75"), Some("0.75"));
        assert_eq!(preset_value("off"), None);
    }

    #[test]
    fn empty_state_is_inactive() {
        let st = AnimationState::default();
        assert!(!st.active());
    }
}
