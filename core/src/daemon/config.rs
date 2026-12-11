//! Daemon view of `config.json`.
//!
//! Ownership: the APP is the single writer (it also serves the UI when the
//! service is off); the daemon reads — at startup, on an explicit
//! `config_changed` command, and on mtime changes as a fallback.
//!
//! The file is written atomically by the app (tmp + rename) so a torn read
//! is impossible; still, a parse failure keeps the previous config and is
//! reported, never fatal.
//!
//! Schema 3 keeps the schema-2 surface and adds opt-in battery care:
//! temperature/drain alerts, the animation-scale hold and background-app
//! hibernation. Everything the app does not need is ignored (old schema-1
//! keys disappear on the first app write).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: u32 = 3;

fn default_true() -> bool {
    true
}

fn default_base() -> String {
    "balance".into()
}

fn default_display_scale() -> String {
    "off".into()
}

fn default_temp_warn_c() -> f32 {
    45.0
}

fn default_drain_rate() -> f32 {
    1.5
}

fn default_hibernate_min() -> u64 {
    5
}

fn default_hibernate_mode() -> String {
    "kill".into()
}

/// Profile ids the engine ships. `sleep` is automatic; the rest are the
/// three user-facing Device Profiles.
pub const USER_PROFILES: &[&str] = &["powersave", "balance", "game"];

/// User intent mirrored from the app. Unknown fields are ignored (the app
/// may add UI-only keys); missing fields fall back to defaults, so a partial
/// file still yields a sane daemon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DaemonConfig {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub dynamic: bool,
    /// Take over MIUI thermal in lockstep with the active Device Profile.
    /// Default on; the vendor map remains the fallback.
    #[serde(default = "default_true")]
    pub custom_thermal: bool,
    #[serde(default = "default_base")]
    pub base_profile: String,
    /// Apps Profile: package -> Device Profile id. Only the three user
    /// profiles are valid (validated by `effective_app_map`).
    #[serde(default)]
    pub app_map: BTreeMap<String, String>,
    /// R&D only: suspend charger input (`input_suspend=1`) while the
    /// service is on. Captured/restored through the bridge holds.
    #[serde(default)]
    pub rnd_input_suspend: bool,
    /// Freq floor audit: re-assert the active profile's CPU floor when an
    /// external writer keeps `scaling_min_freq` high with no activity
    /// (default on; yields to MIUI performance mode, backs off when a
    /// re-assert does not stick).
    #[serde(default = "default_true")]
    pub freq_floor_audit: bool,
    /// Experimental: after a stale MIUI `msm_performance.cpu_min_freq` hold
    /// (default off), write only `cpu_min_freq` to zero so the active
    /// profile's lower floor becomes effective. Never touches cpu_max_freq,
    /// sched_boost, cpu_boost or thermal.
    #[serde(default)]
    pub qos_release: bool,
    /// Adaptive QoS release (with `qos_release` on): release after 3 s of
    /// touchscreen quiet and low PSI CPU pressure instead of the 60 s safe
    /// grace. Default off; the safe mode stays the safe default.
    #[serde(default)]
    pub qos_release_adaptive: bool,
    /// Thermal anticipation (default on, Game profile only): step the
    /// big-cluster cap down up to two OPPs before the MIUI thermal trip
    /// when the battery runs hot, and back up as it cools. Fails closed to
    /// the profile cap on any missing signal.
    #[serde(default = "default_true")]
    pub thermal_anticipation: bool,
    /// Experimental opt-in (default off): raise `/dev/stune/top-app/
    /// schedtune.boost` while the touchscreen is active in idle/browse use
    /// so frequency and placement follow the UI load instead of a floor.
    /// Released to the pack value (0) 3 s after the last touch; the guard
    /// set mirrors the QoS release (no game/sleep, no video/camera/phone/
    /// split, no thermal yield, no MIUI-boost overlap).
    #[serde(default)]
    pub stune_boost: bool,
    /// Opt-in thread placement for apps mapped to Game (default off).
    /// Pins Unity/Unreal main+render threads to the gold cores and restores
    /// the captured affinity on release.
    #[serde(default)]
    pub thread_affinity: bool,
    /// Per-app render scale (`cmd game downscale`), ratio 0.3..0.9.
    /// Empty = native; values are canonicalized/validated by the bridge.
    #[serde(default)]
    pub app_downscale: BTreeMap<String, String>,
    /// Optional system-wide display preset (`off`, `80`, `hd`, ...).
    /// Default off; `wm size`/`wm density` are captured and restored.
    #[serde(default = "default_display_scale")]
    pub display_scale: String,
    /// Daemon log level (`error|warn|info|debug`); None = env/default.
    #[serde(default)]
    pub log_level: Option<String>,
    /// Per-app developer-options spoof (default off). Only the packages in
    /// `dev_hide_apps` are affected, and only while they are in front.
    #[serde(default)]
    pub hide_dev_options: bool,
    /// Packages whose foreground presence makes Developer options / adb read
    /// as off. Restored on leave, lock, screen-off and Service OFF.
    #[serde(default)]
    pub dev_hide_apps: BTreeSet<String>,
    /// Read-only battery temperature warning (notify when the limit is hit).
    #[serde(default)]
    pub temp_warn: bool,
    /// Warning threshold in °C; the warning clears 3 °C below it.
    #[serde(default = "default_temp_warn_c")]
    pub temp_warn_c: f32,
    /// Screen-off drain report + high-drain notification.
    #[serde(default)]
    pub drain_alert: bool,
    /// High-drain threshold in %/h.
    #[serde(default = "default_drain_rate")]
    pub drain_alert_rate: f32,
    /// Optional system animation scale: `off`, `75`, `50`.
    #[serde(default = "default_display_scale")]
    pub animation_scale: String,
    /// Opt-in background-app hibernation after screen-off.
    #[serde(default)]
    pub hibernate_apps: bool,
    /// Minutes of screen-off before hibernation runs.
    #[serde(default = "default_hibernate_min")]
    pub hibernate_min: u64,
    /// `kill` (background processes only) or `stop` (force-stop).
    #[serde(default = "default_hibernate_mode")]
    pub hibernate_mode: String,
    /// Keep Wi-Fi on while the screen is off (only if it was on at screen-off).
    #[serde(default)]
    pub wifi_keep: bool,
    /// Packages to hibernate; empty means the feature does nothing.
    #[serde(default)]
    pub hibernate_pkgs: BTreeSet<String>,
    /// Apps never hibernated even when they are in the selected list.
    #[serde(default)]
    pub protected_apps: BTreeSet<String>,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for DaemonConfig {
    fn default() -> Self {
        DaemonConfig {
            schema: SCHEMA,
            enabled: true,
            dynamic: true,
            custom_thermal: true,
            base_profile: default_base(),
            app_map: BTreeMap::new(),
            rnd_input_suspend: false,
            freq_floor_audit: true,
            qos_release: false,
            qos_release_adaptive: false,
            stune_boost: false,
            thread_affinity: false,
            app_downscale: BTreeMap::new(),
            display_scale: default_display_scale(),
            thermal_anticipation: true,
            log_level: None,
            hide_dev_options: false,
            dev_hide_apps: BTreeSet::new(),
            temp_warn: false,
            temp_warn_c: default_temp_warn_c(),
            drain_alert: false,
            drain_alert_rate: default_drain_rate(),
            animation_scale: default_display_scale(),
            hibernate_apps: false,
            hibernate_min: default_hibernate_min(),
            hibernate_mode: default_hibernate_mode(),
            wifi_keep: false,
            hibernate_pkgs: BTreeSet::new(),
            protected_apps: BTreeSet::new(),
        }
    }
}

impl DaemonConfig {
    /// Fail-closed shape for an unreadable/unsupported config. The daemon may
    /// still run (so the app can repair it), but it must not tune or take over
    /// thermal based on defaults it invented.
    fn fail_closed() -> Self {
        DaemonConfig {
            enabled: false,
            dynamic: false,
            custom_thermal: false,
            freq_floor_audit: false,
            qos_release: false,
            qos_release_adaptive: false,
            ..DaemonConfig::default()
        }
    }
}

mod file;

pub use file::ConfigFile;

impl DaemonConfig {
    /// Validated app map: unknown profile ids are dropped so a typo (or a
    /// stale `boost` mapping) can never reach the engine.
    pub fn effective_app_map(&self) -> BTreeMap<String, String> {
        self.app_map
            .iter()
            .filter(|(_, p)| USER_PROFILES.contains(&p.as_str()))
            .map(|(pkg, p)| (pkg.clone(), p.clone()))
            .collect()
    }

    /// Base profile id validated against the shipped set; unknown values fall
    /// back to `balance` so a typo in config.json can never strand the daemon.
    pub fn effective_base_profile(&self) -> String {
        if USER_PROFILES.contains(&self.base_profile.as_str()) {
            self.base_profile.clone()
        } else {
            "balance".to_string()
        }
    }
}

#[cfg(test)]
mod tests;
