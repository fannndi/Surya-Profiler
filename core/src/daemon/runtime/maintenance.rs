//! Screen-off hibernation scheduling and execution.

use super::*;

impl Runtime {
    /// Arms the one-shot hibernation timer for this screen-off period.
    pub(crate) fn schedule_hibernate(&mut self) {
        let cfg = self.config.get();
        if !cfg.hibernate_apps || cfg.hibernate_pkgs.is_empty() {
            self.hibernate_deadline = None;
            return;
        }
        let minutes = cfg.hibernate_min.clamp(2, 60);
        self.hibernate_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.hibernate_deadline =
            Some(crate::daemon::power::now_ms() + minutes.saturating_mul(60_000));
    }

    /// Runs the selected packages, excluding protected ones and our own. A
    /// charging device is skipped (the screen-off period is not a drain
    /// battery cycle); the deadline is consumed either way.
    pub(crate) fn run_hibernate(&mut self) {
        let cfg = self.config.get().clone();
        if !cfg.enabled || self.restoring {
            return;
        }
        // The 30 s env sample can be stale (or absent before the first
        // sample); read the fuel gauge once more before killing anything.
        let fresh_charging =
            crate::engine::env::PowerProbe::new(&crate::engine::env::default_root())
                .read()
                .status
                .as_deref()
                .is_some_and(|s| s == "charging" || s == "full");
        if fresh_charging || self.env.charging == Some(true) {
            self.log("hibernate: skipped (charging)");
            return;
        }
        let pkgs: Vec<String> = cfg
            .hibernate_pkgs
            .iter()
            .filter(|p| !cfg.protected_apps.contains(*p))
            .filter(|p| p.as_str() != "com.suryaprofiler")
            .cloned()
            .collect();
        if pkgs.is_empty() {
            return;
        }
        let mode = if cfg.hibernate_mode.eq_ignore_ascii_case("stop") {
            "stop".to_string()
        } else {
            "kill".to_string()
        };
        self.log(&format!(
            "hibernate: {} package(s), mode {mode}",
            pkgs.len()
        ));
        crate::daemon::hibernate::spawn(
            pkgs,
            mode,
            self.publisher.clone(),
            self.hibernate_cancel.clone(),
        );
    }
}
