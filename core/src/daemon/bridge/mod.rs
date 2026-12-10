//! MIUI bridge: battery-saver follow + the R&D input-suspend switch.
//!
//! Files:
//! - `holds.rs`    saver/input-suspend hold state machine + persisted file
//! - `sync.rs`     SyncCtx, the pure saver gate, the settings CLI sync
//! - `input_suspend.rs` R&D charger-input suspend hold/restore
//! - `mod.rs`      Bridge (shared state + one Mutex) + recover/release/persist
//!
//! Threading: one `Bridge` shared by the main loop (user_saver read), the
//! bridge sync thread (sync) and the worker (release_all on service-off
//! restore). A single Mutex serializes all state + IO.
//!
//! Restore exclusivity: `release_all` blocks further syncs (`blocked=true`)
//! so a queued foreground context cannot re-engage a saver/input-suspend hold after
//! the service-off restore has started. A failed restore calls `resume()`.

mod affinity;
mod animation;
mod display;
mod downscale;
mod holds;
mod input_suspend;
mod lifecycle;
mod release;
mod store;
mod sync;

#[cfg(test)]
mod tests;
mod thermal;
mod wifi;

pub use holds::HoldsInfo;
pub use holds::ReleaseReport;
pub use sync::SyncCtx;
pub use thermal::cleanup_orphan as cleanup_thermal;
pub use thermal::files_fix as thermal_files_fix;
pub use thermal::files_scan as thermal_files_scan;

/// Read-only thermal takeover inspection for `doctor`.
pub fn thermal_inspect() -> serde_json::Value {
    thermal::inspect()
}

/// Releases every persisted hold without a running daemon.
///
/// Used by the CLI (`clean`, and as the final step of `restore`) and by the
/// app when the service was stopped after a crash. It constructs a normal
/// [`Bridge`] from `holds.json`, so the same state machine and failure rules
/// apply as on the daemon path.
pub fn clean_holds(state_dir: &Path) -> ReleaseReport {
    let publisher = Publisher::new();
    let bridge = Bridge::recover(state_dir, publisher, None);
    // The daemon main loop does this at startup; the CLI path (Service OFF
    // with no daemon) must also release an orphan `input_suspend=1` even
    // when holds.json is missing/corrupt.
    bridge.reconcile_orphan_input_suspend();
    let report = bridge.release_all();
    if report.ok() {
        bridge.resume();
    }
    report
}

use super::Publisher;
use crate::daemon::settings;
use crate::daemon::settings::LiveFlags;
use holds::{Holds, HoldsFile};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI8, Ordering};
use std::sync::{Arc, Mutex};
/// Shared bridge (state + IO), one Mutex serializes everything.
pub struct Bridge {
    holds_path: PathBuf,
    affinity_path: PathBuf,
    animation_path: PathBuf,
    downscale_path: PathBuf,
    display_path: PathBuf,
    publisher: Arc<Publisher>,
    state: Mutex<State>,
    /// Best-effort diagnostics mirror. `diag` must not block for seconds
    /// behind a thermal select/`wm` write holding the state mutex.
    holds_cache: Mutex<HoldsInfo>,
    /// Lock-free attribution mirror: -1 = no hold (arbiter sees live),
    /// 0/1 = the captured user value while a saver hold is active. Kept in
    /// sync with `state` so the decision loop never blocks on the bridge Mutex.
    saver_override: AtomicI8,
    /// Live saver cache; updated write-through after every settings put so
    /// the arbiter never mistakes our own just-written value for user intent.
    flags: Option<Arc<LiveFlags>>,
    /// False during service-off restore: no sync may re-engage a hold.
    blocked: AtomicBool,
}

pub(crate) struct State {
    holds: Holds,
    /// Thread placement (opt-in Game-only): captured affinity per tid.
    affinity: affinity::AffinityState,
    /// Optional system animation-scale hold (global settings).
    animation: animation::AnimationState,
    /// Screen-off Wi-Fi keeper state (transient; no restore).
    wifi: wifi::WifiState,
    /// Per-app render scale holds (cmd game downscale).
    downscale: downscale::DownscaleState,
    /// Optional global display preset (wm size/density).
    display: display::DisplayState,
    /// Per-surface corruption flags from recovery: a corrupt side ledger
    /// cannot reconstruct the user's original, so the surface must not
    /// capture (it would recapture our own applied hold as the "original").
    side_corrupt: SideCorrupt,
    /// Rebuild `/data` map/configs on the first thermal sync after a daemon
    /// restart so ROM updates and the 20–23 -> 60–63 migration are picked up.
    thermal_refresh_pending: bool,
    /// Backoff after a failed `mi_thermald` select/install (avoid a 4 s
    /// blocking retry + log spam on every sync while the daemon is broken).
    thermal_retry: thermal::ThermalRetry,
    /// Missing/corrupt restore state was found while a thermal takeover is
    /// live. Release remains available, but new thermal writes fail closed.
    holds_recovery_blocked: bool,
}

/// Which side ledger (`<surface>.json`) was corrupt at recovery.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SideCorrupt {
    pub(crate) affinity: bool,
    pub(crate) animation: bool,
    pub(crate) downscale: bool,
    pub(crate) display: bool,
}

impl SideCorrupt {
    fn any(&self) -> bool {
        self.affinity || self.animation || self.downscale || self.display
    }
}

impl Bridge {
    /// User-intent saver value for the arbiter: lock-free read (the refresh
    /// happens after every holds mutation).
    pub fn user_saver(&self, live: bool) -> bool {
        match self.saver_override.load(Ordering::Relaxed) {
            0 => false,
            1 => true,
            _ => live,
        }
    }

    /// Keep the polled cache in step with our own write.
    fn set_live_saver(&self, value: bool) {
        if let Some(flags) = &self.flags {
            flags.set_saver(value);
        }
    }

    /// Read-only hold state for `diag`. Uses `try_lock`: a diagnostics
    /// request must never wait behind a 4 s thermal select or a `wm` write.
    pub fn holds_info(&self) -> HoldsInfo {
        let cached = self
            .holds_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Ok(st) = self.state.try_lock() else {
            return cached;
        };
        let info = HoldsInfo {
            saver_held: st.holds.saver_held,
            saver_saved: st.holds.saver_saved,
            input_suspend_held: st.holds.input_suspend_held,
            input_suspend_saved: st.holds.input_suspend_saved.clone(),
            dev_options_held: st.holds.dev_options_held,
            thermal_held: st.holds.thermal_held,
            thermal_saved_sconfig: st.holds.thermal_saved_sconfig,
            thermal_profile: st.holds.thermal_profile.clone(),
            thermal_yield: st.holds.thermal_yield,
            affinity_held: st.affinity.active(),
            affinity_app: st.affinity.target.clone(),
            affinity_threads: st.affinity.threads.len(),
            downscale_held: st.downscale.active(),
            downscale_apps: st.downscale.apps.len(),
            display_held: st.display.active(),
            display_preset: st.display.applied.clone(),
            animation_held: st.animation.active(),
            animation_preset: st.animation.applied.clone(),
        };
        *self.holds_cache.lock().unwrap_or_else(|p| p.into_inner()) = info.clone();
        info
    }

    fn refresh_attribution(&self) {
        let st = self.lock();
        // tri-state mirror: -1 no hold; 0/1 = the captured user value.
        let v: i8 = if st.holds.saver_held {
            if st.holds.user_saver(false) {
                1
            } else {
                0
            }
        } else {
            -1
        };
        self.saver_override.store(v, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn log_event(&self, msg: String) {
        self.publisher.log(&format!("bridge: {msg}"));
    }
}
