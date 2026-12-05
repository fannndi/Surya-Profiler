//! Restore gate + sync/release orchestration.

use super::*;

impl Bridge {
    /// Starts the restore gate immediately...
    pub(crate) fn begin_restore(&self) {
        self.blocked.store(true, Ordering::Release);
    }

    /// True when `holds.json` or any side hold has active state.
    pub(crate) fn has_holds(&self) -> bool {
        let st = self.lock();
        st.holds.any_held()
            || st.affinity.managed()
            || st.downscale.active()
            || st.display.active()
            || st.animation.active()
            || thermal::marker_exists()
            || thermal::map_contains_owned()
            || thermal::read_i32(&thermal::sconfig_path()).is_some_and(thermal::is_custom_index)
    }

    /// One full sync: MIUI saver follow, R&D input suspend, thermal profile,
    /// opt-in thread placement. Serialized by the internal Mutex; safe to call
    /// after every decision.
    ///
    /// The restore gate is checked *inside* the lock. `release_all` takes the
    /// same lock before it writes anything back, so a sync either completes
    /// before the release (and is then undone by it) or observes the gate and
    /// returns without touching the device.
    pub(crate) fn sync(&self, ctx: &SyncCtx) {
        // Phase 1: short, latency-sensitive holds. Update saver attribution
        // before thermal/downscale subprocess work so a foreground change
        // during a slow select cannot keep the old saver decision alive.
        let (saver_changed, input_suspend_changed, dev_options_changed) = {
            let mut st = self.lock();
            if self.blocked.load(Ordering::Acquire) || !ctx.enabled {
                return;
            }
            (
                self.sync_saver(&mut st, ctx),
                self.sync_input_suspend(&mut st, ctx),
                self.sync_dev_options(&mut st, ctx),
            )
        };
        if saver_changed || input_suspend_changed || dev_options_changed {
            self.refresh_attribution();
            let st = self.lock();
            let _ = self.persist(&st);
        }

        // Phase 2: slower tuning holds. A second gate check prevents a restore
        // that began between phases from re-engaging anything.
        let (
            thermal_changed,
            affinity_changed,
            downscale_changed,
            display_changed,
            animation_changed,
        ) = {
            let mut st = self.lock();
            if self.blocked.load(Ordering::Acquire) || !ctx.enabled {
                return;
            }
            let thermal_changed = self.sync_thermal(&mut st, ctx);
            // Split borrows so each surface can persist its capture before
            // its first device write (saver/input/thermal already do this).
            let State {
                affinity,
                downscale,
                display,
                animation,
                ..
            } = &mut *st;
            let affinity_changed =
                affinity::sync_with(affinity, ctx, |a| self.persist_affinity_state(a));
            let downscale_changed =
                downscale::sync_ctx_with(downscale, ctx, |d| self.persist_downscale_state(d));
            let display_changed =
                display::sync_ctx_with(display, ctx, |d| self.persist_display_state(d));
            let animation_changed = animation::sync_with(animation, &ctx.animation_scale, |a| {
                self.persist_animation_state(a)
            });
            (
                thermal_changed,
                affinity_changed,
                downscale_changed,
                display_changed,
                animation_changed,
            )
        };
        {
            let mut st = self.lock();
            if !self.blocked.load(Ordering::Acquire) && ctx.enabled {
                let _ = wifi::sync(&mut st.wifi, ctx);
            }
        }
        if thermal_changed {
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
    }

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
                    let v = value.as_deref().unwrap_or("0");
                    if let Err(e) = settings::put_verified("global", key, v) {
                        ok = false;
                        self.log_event(format!("developer-options restore {key}={v} failed: {e}"));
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

    /// Re-enable syncs after a failed restore (the service stays alive).
    pub(crate) fn resume(&self) {
        self.blocked.store(false, Ordering::Release);
    }

    /// Crash recovery: restore thread placement left by a previous daemon
    /// before the first decision. The next sync re-applies if the game is
    /// still foreground and the feature is enabled.
    pub(crate) fn reconcile_orphan_affinity(&self) {
        let mut st = self.lock();
        if !st.affinity.managed() {
            return;
        }
        let changed = affinity::reconcile(&mut st.affinity);
        if changed {
            let _ = self.persist_affinity(&st);
        }
    }
}
