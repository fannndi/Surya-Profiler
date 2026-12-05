//! Per-surface restore report for Service OFF / clean exit.

use serde::{Deserialize, Serialize};

/// Outcome of releasing every bridge hold for Service OFF / clean exit.
///
/// Every surface must be restored successfully before the service may stop.
/// A `false` field means the live device may still carry our value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseReport {
    pub saver_ok: bool,
    pub input_suspend_ok: bool,
    pub thermal_ok: bool,
    /// Per-app developer-options capture restore.
    #[serde(default)]
    pub dev_options_ok: bool,
    /// Thread placement (opt-in) captured affinity restore.
    #[serde(default)]
    pub affinity_ok: bool,
    /// Per-app render-scale holds (cmd game downscale) restore.
    #[serde(default)]
    pub downscale_ok: bool,
    /// Global display preset (wm size/density) restore.
    #[serde(default)]
    pub display_ok: bool,
    /// Optional animation-scale restore.
    #[serde(default)]
    pub animation_ok: bool,
}

impl Default for ReleaseReport {
    fn default() -> Self {
        ReleaseReport {
            saver_ok: true,
            input_suspend_ok: true,
            thermal_ok: true,
            dev_options_ok: true,
            affinity_ok: true,
            downscale_ok: true,
            display_ok: true,
            animation_ok: true,
        }
    }
}

impl ReleaseReport {
    pub fn ok(&self) -> bool {
        self.saver_ok
            && self.input_suspend_ok
            && self.thermal_ok
            && self.dev_options_ok
            && self.affinity_ok
            && self.downscale_ok
            && self.display_ok
            && self.animation_ok
    }

    /// Machine-readable failure names for logs/diagnostics.
    pub fn failures(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.saver_ok {
            out.push("saver");
        }
        if !self.input_suspend_ok {
            out.push("input_suspend");
        }
        if !self.dev_options_ok {
            out.push("dev_options");
        }
        if !self.thermal_ok {
            out.push("thermal");
        }
        if !self.affinity_ok {
            out.push("affinity");
        }
        if !self.downscale_ok {
            out.push("downscale");
        }
        if !self.display_ok {
            out.push("display");
        }
        if !self.animation_ok {
            out.push("animation");
        }
        out
    }
}
