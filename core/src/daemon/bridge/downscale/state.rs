//! Per-app downscale hold state + capture/restore (`downscale.json`).
//!
//! Persistent while Service ON (the platform override survives app restarts),
//! restored on config Off / package removal / Service OFF / daemon exit.
//! `last_checked` is transient and only forces a re-verify when a configured
//! app becomes foreground again.

use super::platform_compat::{self, Host};
use super::ratios;
use crate::logging::{self, Level};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod release;
pub(crate) use release::release;
use release::restore_one;

/// One package we downscaled, including the value to restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AppliedApp {
    /// Canonical factor we wrote (`0.65`).
    pub applied: String,
    /// Previous override: `None` = native/off, `Some("0.8")` = MIUI/user.
    pub prior: Option<String>,
}

/// Persisted state (`<state_dir>/downscale.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) struct DownscaleState {
    #[serde(default)]
    pub apps: BTreeMap<String, AppliedApp>,
    #[serde(skip)]
    supported: Option<bool>,
    /// Retry a failed capability probe instead of disabling render scale for
    /// the whole daemon lifetime.
    #[serde(skip)]
    supported_retry_at: Option<std::time::Instant>,
    #[serde(skip)]
    last_checked: Option<String>,
}

impl DownscaleState {
    pub(crate) fn active(&self) -> bool {
        !self.apps.is_empty()
    }
}

/// Reconciles the desired map against the live holds.
/// Returns true when the persisted state changed.
/// The prior
/// override is persisted before `cmd game downscale` so a crash or a
/// read-back failure cannot make us capture our own ratio as the user's
/// original.
pub(crate) fn sync_with<F>(
    st: &mut DownscaleState,
    desired: &BTreeMap<String, String>,
    foreground: Option<&str>,
    mut persist: F,
) -> bool
where
    F: FnMut(&DownscaleState) -> Result<(), String>,
{
    let host = Host::detect();
    let probe_due = match st.supported {
        Some(true) => false,
        Some(false) => st
            .supported_retry_at
            .is_none_or(|at| std::time::Instant::now() >= at),
        None => true,
    };
    if probe_due {
        let supported = host.supported();
        st.supported = Some(supported);
        st.supported_retry_at = if supported {
            None
        } else {
            Some(std::time::Instant::now() + std::time::Duration::from_secs(60))
        };
    }
    if st.supported != Some(true) {
        if st.active() {
            warn("cmd game downscale is unavailable; keeping existing holds".into());
        }
        return false;
    }

    let mut wanted = BTreeMap::new();
    // A crafted/legacy config must not downscale a system package. The list
    // is only read once per sync; an unreadable list keeps the name-only
    // guard (host/simulation, early boot).
    let user_apps = host.user_apps();
    for (pkg, raw) in desired {
        if !allowed_pkg(pkg) {
            warn(format!("{pkg}: protected package; render scale ignored"));
            continue;
        }
        if user_apps
            .as_ref()
            .is_some_and(|apps| !apps.contains(pkg.as_str()))
        {
            warn(format!(
                "{pkg}: not an installed user app; render scale ignored"
            ));
            continue;
        }
        match ratios::canonical(raw) {
            Some(ratio) => {
                wanted.insert(pkg.clone(), ratio.to_string());
            }
            None => warn(format!("{pkg}: invalid downscale ratio '{raw}'")),
        }
    }

    let mut changed = false;

    // Restore apps that are no longer configured.
    let removed: Vec<String> = st
        .apps
        .keys()
        .filter(|pkg| !wanted.contains_key(*pkg))
        .cloned()
        .collect();
    for pkg in removed {
        if restore_one(&host, &pkg, st.apps.get(&pkg).cloned()) {
            st.apps.remove(&pkg);
            changed = true;
        }
    }

    // Foreground changes trigger one verification/re-assert per app visit.
    let check = st.last_checked.as_deref() != foreground;
    st.last_checked = foreground.map(str::to_string);

    for (pkg, ratio) in &wanted {
        if let Some(rec) = st.apps.get(pkg).cloned() {
            if rec.applied == *ratio {
                if check && foreground == Some(pkg.as_str()) {
                    match host.current(pkg) {
                        Some(Some(live)) if live == *ratio => {}
                        Some(live) => {
                            info(format!(
                                "{pkg}: MIUI changed downscale to {}; re-asserting {ratio}",
                                live.map(|v| ratios::label(&v))
                                    .unwrap_or_else(|| "native".into())
                            ));
                            if let Err(e) = host.apply(pkg, ratio) {
                                warn(format!("{pkg}: re-assert failed: {e}"));
                            }
                        }
                        None => warn(format!("{pkg}: could not verify downscale")),
                    }
                }
                continue;
            }
            match host.apply(pkg, ratio) {
                Ok(()) => {
                    let old = st
                        .apps
                        .get(pkg)
                        .map(|r| r.applied.clone())
                        .unwrap_or_default();
                    if let Some(rec) = st.apps.get_mut(pkg) {
                        rec.applied = ratio.clone();
                    }
                    info(format!(
                        "{pkg}: downscale {} -> {}",
                        ratios::label(&old),
                        ratios::label(ratio)
                    ));
                    changed = true;
                }
                Err(e) => warn(format!("{pkg}: downscale change failed: {e}")),
            }
            continue;
        }

        let Some(prior) = host.current(pkg) else {
            warn(format!(
                "{pkg}: prior downscale capture failed; not applying"
            ));
            continue;
        };
        // Write-ahead: record the prior before touching the compat state.
        st.apps.insert(
            pkg.clone(),
            AppliedApp {
                applied: ratio.clone(),
                prior: prior.clone(),
            },
        );
        if let Err(e) = persist(st) {
            warn(format!("{pkg}: prior capture persist failed: {e}"));
            st.apps.remove(pkg);
            continue;
        }
        match host.apply(pkg, ratio) {
            Ok(()) => {
                info(format!(
                    "{pkg}: downscale {} (prior {})",
                    ratios::label(ratio),
                    platform_compat::prior_label(&prior)
                ));
                changed = true;
            }
            Err(e) => {
                // The command can fail after the platform already applied
                // the change (read-back timeout). Re-read; keep the record
                // only when the live value really is our ratio.
                let live = host.current(pkg);
                if live == Some(Some(ratio.clone())) {
                    warn(format!(
                        "{pkg}: downscale applied but read-back reported {e}; keeping prior"
                    ));
                    changed = true;
                } else {
                    warn(format!("{pkg}: downscale apply failed: {e}"));
                    st.apps.remove(pkg);
                    let _ = persist(st);
                }
            }
        }
    }

    if st.apps.is_empty() {
        st.last_checked = None;
    }
    changed
}

/// Never touch SystemUI/launcher/self; the compat change can restart them.
fn allowed_pkg(pkg: &str) -> bool {
    !matches!(
        pkg,
        "android" | "com.android.systemui" | "com.miui.home" | "com.suryaprofiler"
    )
}

fn info(msg: String) {
    logging::write(Level::Info, "downscale", &msg);
}

fn warn(msg: String) {
    logging::write(Level::Warn, "downscale", &msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_system_ui_launcher_and_self() {
        for pkg in [
            "android",
            "com.android.systemui",
            "com.miui.home",
            "com.suryaprofiler",
        ] {
            assert!(!allowed_pkg(pkg), "{pkg}");
        }
        assert!(allowed_pkg("com.netmarble.skiagb"));
        assert!(allowed_pkg("com.ss.android.ugc.trill"));
    }
}
