//! Global display-scale hold (`display.json`).
//!
//! `wm size` + `wm density` are runtime overrides that persist beyond the
//! daemon. We capture the user's exact originals (including a density such as
//! 400) and restore them on Off / Service OFF / daemon exit.

use super::presets;
use super::wm::{Host, WmSnapshot};
use crate::logging::{self, Level};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) struct DisplayState {
    /// Applied preset id (`"hd"`), `None` = native.
    #[serde(default)]
    pub applied: Option<String>,
    /// Exact original overrides captured before the first apply.
    #[serde(default)]
    pub original: Option<WmSnapshot>,
    /// Transient: the live wm values were verified after the last start.
    #[serde(skip)]
    verified: bool,
    /// Transient re-assert throttle: consecutive failed re-asserts and the
    /// last attempt time. A broken `wm` must not be re-spawned on every
    /// sync (2×5 s timeouts each) forever.
    #[serde(skip)]
    reassert_failures: u8,
    #[serde(skip)]
    reassert_cooldown: Option<std::time::Instant>,
}

/// Cooldown after failed re-asserts, by consecutive failure count.
fn reassert_backoff(failures: u8) -> std::time::Duration {
    match failures {
        0 | 1 => std::time::Duration::ZERO,
        2 => std::time::Duration::from_secs(60),
        _ => std::time::Duration::from_secs(300),
    }
}

impl DisplayState {
    pub(crate) fn active(&self) -> bool {
        self.applied.is_some() || self.original.is_some()
    }
}

/// Reconciles the desired preset; returns true when persisted state changed.
/// The persistence callback is
/// invoked after the original capture and before the device write, so a
/// crash cannot adopt our own preset as the user's original.
pub(crate) fn sync_with<F>(st: &mut DisplayState, desired_raw: &str, mut persist: F) -> bool
where
    F: FnMut(&DisplayState) -> Result<(), String>,
{
    let desired = match presets::canonical(desired_raw) {
        Some(v) => v,
        None => {
            warn(format!(
                "display_scale '{desired_raw}' is unknown; keeping native"
            ));
            "off"
        }
    };
    if st.applied.as_deref() == Some(desired) {
        if desired != "off" && !st.verified {
            let cooling = st
                .reassert_cooldown
                .is_some_and(|t| t.elapsed() < reassert_backoff(st.reassert_failures));
            if !cooling {
                let host = Host::detect();
                if let Some(p) = presets::find(desired) {
                    let size = format!("{}x{}", p.width, p.height);
                    let want_density = p.density.to_string();
                    let mismatch = host.read().is_none_or(|live| {
                        live.size.as_deref() != Some(size.as_str())
                            || live.density.as_deref() != Some(want_density.as_str())
                    });
                    if !mismatch {
                        st.verified = true;
                        st.reassert_failures = 0;
                        st.reassert_cooldown = None;
                    } else {
                        match host.apply(&size, p.density) {
                            Ok(()) => {
                                st.verified = true;
                                st.reassert_failures = 0;
                                st.reassert_cooldown = None;
                                info(format!("display: re-asserted {size} @ {}dpi", p.density));
                                return true;
                            }
                            Err(e) => {
                                warn(format!("display re-assert failed: {e}"));
                                st.reassert_failures = st.reassert_failures.saturating_add(1);
                                st.reassert_cooldown = Some(std::time::Instant::now());
                            }
                        }
                    }
                }
            }
        }
        return false;
    }
    if desired == "off" {
        return match release(st) {
            Ok(changed) => changed,
            Err(e) => {
                warn(format!("display restore failed: {e}"));
                false
            }
        };
    }

    let host = Host::detect();
    if st.original.is_none() {
        let Some(original) = host.read() else {
            warn("wm size/density capture failed; not applying display preset".into());
            return false;
        };
        st.original = Some(original);
        // Write-ahead: the restore point must be durable before the first
        // device write. Otherwise a crash leaves our preset as the "stock"
        // value on the next start (wm overrides survive a reboot).
        if let Err(e) = persist(st) {
            warn(format!("display capture persist failed: {e}"));
            st.original = None;
            return false;
        }
    }
    let Some(p) = presets::find(desired) else {
        return false;
    };
    let size = format!("{}x{}", p.width, p.height);
    match host.apply(&size, p.density) {
        Ok(()) => {
            info(format!("display: {size} @ {}dpi ({})", p.density, p.id));
            st.applied = Some(desired.to_string());
            st.verified = true;
            st.reassert_failures = 0;
            st.reassert_cooldown = None;
            // Best effort: the capture is already durable; losing the
            // `applied` marker only causes a re-apply next start.
            let _ = persist(st);
            true
        }
        Err(e) => {
            warn(format!("display apply {size} @ {} failed: {e}", p.density));
            // A partial write is possible; put the user's originals back.
            if let Some(original) = st.original.clone() {
                if host.restore(&original).is_ok() {
                    st.original = None;
                    st.applied = None;
                    let _ = persist(st);
                }
            }
            false
        }
    }
}

/// Restores the captured originals; a failure keeps the hold for retry.
pub(crate) fn release(st: &mut DisplayState) -> Result<bool, String> {
    if !st.active() {
        return Ok(false);
    }
    let host = Host::detect();
    // Live-first even after a failed verify/restore or a daemon restart
    // (`verified` is skip-serialized, so a recovered hold is never
    // "verified"): a user change made while the hold was engaged must win
    // over the stale capture.
    if let Some(p) = st.applied.as_deref().and_then(presets::find) {
        let want = WmSnapshot {
            size: Some(format!("{}x{}", p.width, p.height)),
            density: Some(p.density.to_string()),
        };
        if host.read().is_some_and(|live| live != want) {
            warn("display changed by the user/MIUI; leaving the newer value".into());
            st.applied = None;
            st.original = None;
            st.verified = false;
            return Ok(true);
        }
    }
    let original = st.original.clone().unwrap_or_default();
    if let Err(e) = host.restore(&original) {
        // The device may be half-restored (e.g. size reset, density still
        // ours). Force the next sync to re-assert or retry instead of
        // believing the old `verified` flag.
        st.verified = false;
        return Err(e);
    }
    info(format!("display: restored {}", describe(&original)));
    st.applied = None;
    st.original = None;
    st.verified = false;
    st.reassert_failures = 0;
    st.reassert_cooldown = None;
    Ok(true)
}

fn describe(s: &WmSnapshot) -> String {
    let size = s.size.as_deref().unwrap_or("physical");
    let density = s.density.as_deref().unwrap_or("physical");
    format!("size {size}, density {density}")
}

fn info(msg: String) {
    logging::write(Level::Info, "display", &msg);
}

fn warn(msg: String) {
    logging::write(Level::Warn, "display", &msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_native() {
        let st = DisplayState::default();
        assert!(!st.active());
        assert!(presets::find("hd").is_some());
        assert_eq!(presets::PRESETS.len(), 7);
    }
}
