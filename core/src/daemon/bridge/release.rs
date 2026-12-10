//! Service-off / exit restore: writes the user's captured values back.

use super::*;

impl Bridge {
    /// Writes the user's captured values back (service-off restore / exit).
    ///
    /// Returns a per-surface report: Service OFF is only allowed when every
    /// surface succeeded. The gate is closed while holding the state lock, so
    /// no sync can slip between the release and the blocked flag.
    pub(crate) fn release_all(&self) -> ReleaseReport {
        let mut report = ReleaseReport::default();
        let mut changed = false;
        let mut affinity_changed = false;
        let mut downscale_changed = false;
        let mut display_changed = false;
        let mut animation_changed = false;
        {
            let mut st = self.lock();
            self.blocked.store(true, Ordering::Release);

            if st.holds.saver_held {
                let saved = st.holds.saver_saved;
                let value = if saved { "1" } else { "0" };
                match settings::put_verified("global", settings::SAVER_KEY, value) {
                    Ok(()) => {
                        self.log_event("MIUI saver restored".into());
                        self.set_live_saver(saved);
                        st.holds.saver_held = false;
                        changed = true;
                    }
                    Err(e) => {
                        report.saver_ok = false;
                        self.log_event(format!("MIUI saver restore failed: {e}"));
                    }
                }
            }

            if st.holds.input_suspend_held {
                let value = st
                    .holds
                    .input_suspend_saved
                    .clone()
                    .unwrap_or_else(|| "0".into());
                match super::input_suspend::write_verified(&value) {
                    Ok(()) => {
                        self.log_event(format!("R&D input suspend OFF (node {value})"));
                        st.holds.input_suspend_held = false;
                        st.holds.input_suspend_saved = None;
                        changed = true;
                    }
                    Err(e) => {
                        report.input_suspend_ok = false;
                        self.log_event(format!("R&D input suspend release failed: {e}"));
                    }
                }
            }

            if st.holds.dev_options_held {
                let saved = st.holds.dev_options_saved.clone();
                let pairs = [
                    (settings::DEV_SETTINGS_KEY, saved.development_settings),
                    (settings::ADB_KEY, saved.adb),
                    (settings::ADB_WIFI_KEY, saved.adb_wifi),
                ];
                let mut ok = true;
                for (key, value) in pairs {
                    // A key captured as absent is deleted, never restored as
                    // a fabricated "0" (same contract as the sync path and
                    // the animation hold).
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
                    self.log_event("developer options restored".into());
                    st.holds.dev_options_held = false;
                    st.holds.dev_options_saved = Default::default();
                    changed = true;
                } else {
                    report.dev_options_ok = false;
                }
            }

            let thermal_needed = st.holds.thermal_held
                || thermal::marker_exists()
                || thermal::map_contains_owned()
                || thermal::read_i32(&thermal::sconfig_path())
                    .is_some_and(thermal::is_custom_index);
            let thermal_released = self.release_thermal_locked(&mut st);
            report.thermal_ok = !thermal_needed || thermal_released;
            if thermal_released {
                changed = true;
            }

            match affinity::release(&mut st.affinity) {
                Ok(released) => affinity_changed = released,
                Err(e) => {
                    report.affinity_ok = false;
                    self.log_event(format!("thread placement release failed: {e}"));
                }
            }

            match downscale::release(&mut st.downscale) {
                Ok(released) => downscale_changed = released,
                Err(e) => {
                    report.downscale_ok = false;
                    self.log_event(format!("render-scale release failed: {e}"));
                }
            }

            match display::release(&mut st.display) {
                Ok(released) => display_changed = released,
                Err(e) => {
                    report.display_ok = false;
                    self.log_event(format!("display-scale release failed: {e}"));
                }
            }

            match animation::release(&mut st.animation) {
                Ok(released) => animation_changed = released,
                Err(e) => {
                    report.animation_ok = false;
                    self.log_event(format!("animation-scale release failed: {e}"));
                }
            }
        }
        if changed {
            self.refresh_attribution();
            let st = self.lock();
            let _ = self.persist(&st);
        }
        if affinity_changed {
            let st = self.lock();
            let _ = self.persist_affinity(&st);
        }
        if downscale_changed {
            let st = self.lock();
            let _ = self.persist_downscale(&st);
        }
        if display_changed {
            let st = self.lock();
            let _ = self.persist_display(&st);
        }
        if animation_changed {
            let st = self.lock();
            let _ = self.persist_animation(&st);
        }
        if report.ok() {
            self.log_event("all holds released".into());
        } else {
            self.log_event(format!("release incomplete: {:?}", report.failures()));
        }
        report
    }
}
