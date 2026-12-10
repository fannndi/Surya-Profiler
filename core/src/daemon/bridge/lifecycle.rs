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
            // Fail closed on a corrupt side ledger: without the original the
            // capture would adopt our own applied hold as the "original".
            let side_corrupt = st.side_corrupt;
            // Split borrows so each surface can persist its capture before
            // its first device write (saver/input/thermal already do this).
            let State {
                affinity,
                downscale,
                display,
                animation,
                ..
            } = &mut *st;
            let affinity_changed = if side_corrupt.affinity {
                false
            } else {
                affinity::sync_with(affinity, ctx, |a| self.persist_affinity_state(a))
            };
            let downscale_changed = if side_corrupt.downscale {
                false
            } else {
                downscale::sync_ctx_with(downscale, ctx, |d| self.persist_downscale_state(d))
            };
            let display_changed = if side_corrupt.display {
                false
            } else {
                display::sync_ctx_with(display, ctx, |d| self.persist_display_state(d))
            };
            let animation_changed = if side_corrupt.animation {
                false
            } else {
                animation::sync_with(animation, &ctx.animation_scale, |a| {
                    self.persist_animation_state(a)
                })
            };
            (
                thermal_changed,
                affinity_changed,
                downscale_changed,
                display_changed,
                animation_changed,
            )
        };
        {
            let action = {
                let mut st = self.lock();
                if !self.blocked.load(Ordering::Acquire) && ctx.enabled {
                    wifi::plan(&mut st.wifi, ctx)
                } else {
                    wifi::WifiAction::None
                }
            };
            if !matches!(action, wifi::WifiAction::None) {
                // Heavy IO (up to ~11 s) without the state mutex; the gate
                // is re-checked before the outcome lands.
                let outcome = wifi::execute(&action);
                let mut st = self.lock();
                if !self.blocked.load(Ordering::Acquire) && ctx.enabled {
                    wifi::apply(&mut st.wifi, &action, outcome);
                }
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
