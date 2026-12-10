//! Sync context, the pure saver gate and the MIUI saver IO.
//!
//! Inherent impl for [`Bridge`](super::Bridge) (defined in `mod.rs`); the
//! state machine lives in `holds.rs`. Every sync runs under the bridge
//! Mutex held by the caller.

use super::holds::{DevOptionsAction, DevOptionsSaved, SaverAction};
use super::{Bridge, State};
use crate::daemon::settings;
use std::collections::{BTreeMap, BTreeSet};

/// Everything the bridge sync needs about the current world.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncCtx {
    /// Service enabled. A disabled service must never re-engage a hold
    /// (Service OFF recovery / stale supervisor tick).
    pub enabled: bool,
    pub last_real: Option<String>,
    pub screen_on: bool,
    pub locked: bool,
    pub dynamic: bool,
    /// Validated app map (only the three user profiles).
    pub app_map: BTreeMap<String, String>,
    /// Split screen active: dual-app mode disables the per-app saver follow.
    pub multi_window: bool,
    /// Last polled MIUI saver flag (LiveFlags cache; avoids a subprocess per sync).
    pub live_saver: bool,
    /// Profile the app/daemon is applying (thermal takeover follows it).
    pub profile: Option<String>,
    /// User switch: take over MIUI thermal per profile (default on).
    pub custom_thermal: bool,
    /// R&D-only global charger-input suspend.
    pub rnd_input_suspend: bool,
    /// Keep Wi-Fi on while the screen is off (opt-in; no restore).
    pub wifi_keep: bool,
    /// Opt-in thread placement for apps mapped to Game.
    pub thread_affinity: bool,
    /// Per-app render scale (canonical 0.3..0.9).
    pub app_downscale: BTreeMap<String, String>,
    /// Optional system-wide display preset (`off`, `hd`, `80`, ...).
    pub display_scale: String,
    /// Optional system animation scale (`off`, `75`, `50`).
    pub animation_scale: String,
    /// Per-app Developer options / adb spoof (default off).
    pub hide_dev_options: bool,
    pub dev_hide_apps: BTreeSet<String>,
    /// Package seen in `am_proc_start` before its resume event; only used to
    /// pre-arm the developer-options hold (never for the profile decision).
    pub prearm: Option<String>,
}

impl Bridge {
    pub(super) fn sync_saver(&self, st: &mut State, ctx: &SyncCtx) -> bool {
        let want = saver_want(ctx);
        // On the first engage, read the live value synchronously; the polled
        // cache can be up to one cadence stale and would capture the wrong
        // restore point (e.g. re-enable the user's saver on Service OFF).
        // A failed read must defer the hold, not fall back to a stale cache.
        let live = if want && !st.holds.saver_held {
            match settings::read_strict("global", settings::SAVER_KEY) {
                Ok(Some(v)) => v == "1" || v.eq_ignore_ascii_case("true"),
                Ok(None) => false,
                Err(e) => {
                    self.log_event(format!("MIUI saver capture failed: {e}; deferring hold"));
                    return false;
                }
            }
        } else {
            ctx.live_saver
        };
        let (next, action) = st.holds.request_saver(live, want);
        let changed = next != st.holds;
        match action {
            SaverAction::TurnOn => {
                let previous = st.holds.clone();
                // Write-ahead: a crash after the device write but before the
                // hold was persisted would otherwise leave low_power=1 with no
                // restore point. Persist first, then write; a failed write is
                // retried by the next sync (the hold stays engaged).
                st.holds = next;
                if let Err(e) = self.persist(st) {
                    st.holds = previous;
                    self.log_event(format!("MIUI saver hold persist failed: {e}"));
                    return false;
                }
                match settings::put_verified("global", settings::SAVER_KEY, "1") {
                    Ok(()) => {
                        self.log_event(format!(
                            "MIUI saver ON ({})",
                            ctx.last_real.as_deref().unwrap_or("?")
                        ));
                        self.set_live_saver(true);
                        true
                    }
                    Err(e) => {
                        self.log_event(format!("MIUI saver write failed: {e}"));
                        false
                    }
                }
            }
            SaverAction::Restore => {
                let value = if next.saver_saved { "1" } else { "0" };
                match settings::put_verified("global", settings::SAVER_KEY, value) {
                    Ok(()) => {
                        self.log_event("MIUI saver restored".into());
                        self.set_live_saver(next.saver_saved);
                        st.holds = next;
                        true
                    }
                    Err(e) => {
                        self.log_event(format!("MIUI saver restore failed: {e}"));
                        false
                    }
                }
            }
            SaverAction::Keep => {
                st.holds = next;
                changed
            }
            SaverAction::None => false,
        }
    }
}

impl Bridge {
    /// Developer-options spoof: capture the user's three global values on the
    /// first engage, write 0 while a selected app is in front, restore on
    /// leave/lock/screen-off/Service OFF. The capture is a write-ahead hold
    /// (persisted before the device write) so a crash cannot lose it.
    pub(super) fn sync_dev_options(&self, st: &mut State, ctx: &SyncCtx) -> bool {
        let want = devopt_want(ctx);
        let live = if want {
            match capture_dev_options() {
                Ok(live) => live,
                Err(e) => {
                    // A failed `settings get` is not an absent key. Engaging
                    // with a fabricated None capture would later restore a
                    // fabricated 0 (silently disabling adb/developer options).
                    self.log_event(format!(
                        "developer-options capture failed: {e}; not engaging"
                    ));
                    return false;
                }
            }
        } else {
            DevOptionsSaved::default()
        };
        let (next, action) = st.holds.request_dev_options(live.clone(), want);
        let changed = next != st.holds;
        let keys = [
            (
                settings::DEV_SETTINGS_KEY,
                live.development_settings.as_deref(),
            ),
            (settings::ADB_KEY, live.adb.as_deref()),
            (settings::ADB_WIFI_KEY, live.adb_wifi.as_deref()),
        ];
        match action {
            DevOptionsAction::Engage => {
                let previous = st.holds.clone();
                st.holds = next;
                if let Err(e) = self.persist(st) {
                    st.holds = previous;
                    self.log_event(format!("developer-options hold persist failed: {e}"));
                    return false;
                }
                let mut ok = true;
                for (key, value) in keys {
                    if value.is_none_or(|v| v == "0") {
                        continue;
                    }
                    if let Err(e) = settings::put_verified("global", key, "0") {
                        ok = false;
                        self.log_event(format!("developer-options write {key}=0 failed: {e}"));
                    }
                }
                if ok {
                    self.log_event("developer options hidden for the foreground app".into());
                }
                ok || changed
            }
            DevOptionsAction::Keep => {
                st.holds = next;
                changed
            }
            DevOptionsAction::Restore(saved) => {
                let pairs = [
                    (settings::DEV_SETTINGS_KEY, saved.development_settings),
                    (settings::ADB_KEY, saved.adb),
                    (settings::ADB_WIFI_KEY, saved.adb_wifi),
                ];
                let mut ok = true;
                for (key, value) in pairs {
                    // A key captured as absent must be deleted on release,
                    // not restored as a fabricated "0" — a value the user
                    // never had (the framework default for the developer
                    // settings master switch is on). Same contract as the
                    // animation-scale hold.
                    let res = match value.as_deref() {
                        Some(v) => settings::put_verified("global", key, v),
                        None => settings::delete_verified("global", key),
                    };
                    if let Err(e) = res {
                        ok = false;
                        self.log_event(format!("developer-options restore {key} failed: {e}"));
                    }
                }
                if ok {
                    st.holds = next;
                    self.log_event("developer options restored".into());
                }
                ok
            }
            DevOptionsAction::None => false,
        }
    }
}

/// The developer-options spoof wants OFF: Dynamic ON, a selected app in
/// front (or pre-armed from `am_proc_start`), screen visible and unlocked.
fn devopt_want(ctx: &SyncCtx) -> bool {
    let selected = |pkg: Option<&str>| pkg.is_some_and(|p| ctx.dev_hide_apps.contains(p));
    ctx.dynamic
        && ctx.hide_dev_options
        && !ctx.multi_window
        && ctx.screen_on
        && !ctx.locked
        && (selected(ctx.last_real.as_deref()) || selected(ctx.prearm.as_deref()))
}

fn capture_dev_options() -> Result<DevOptionsSaved, String> {
    Ok(DevOptionsSaved {
        development_settings: settings::read_strict("global", settings::DEV_SETTINGS_KEY)?,
        adb: settings::read_strict("global", settings::ADB_KEY)?,
        adb_wifi: settings::read_strict("global", settings::ADB_WIFI_KEY)?,
    })
}

// --- pure gate (unit tested; the sync function above only wires IO) ---------

/// The profile the app map assigns to the current foreground, if any.
fn mapped_profile(ctx: &SyncCtx) -> Option<&str> {
    ctx.last_real
        .as_deref()
        .and_then(|p| ctx.app_map.get(p))
        .map(|s| s.as_str())
}

/// Saver follow wants the saver ON: Dynamic ON + a powersave-mapped app in
/// front + screen visible & unlocked.
fn saver_want(ctx: &SyncCtx) -> bool {
    ctx.dynamic
        && !ctx.multi_window
        && mapped_profile(ctx) == Some("powersave")
        && ctx.screen_on
        && !ctx.locked
}

#[cfg(test)]
mod tests;
