//! The event side of the main loop: state emission + apply/restore events.
//!
//! Inherent impl for [`Runtime`](super::Runtime) (defined in `mod.rs`).
//! The impl blocks are split for file size: this one holds logging +
//! snapshot emission + applied/restored handling; see `commands.rs`
//! (dispatch) and `evaluate.rs` (decision + supervisor).

use super::insight::InsightPayload;
use super::power::{PowerSample, PowerTick};
use super::worker;
use super::worker::RestoredEvent;

mod maintenance;
use super::{observer, Runtime};
use super::{Event, Snapshot};
use crate::engine::env::EnvSnapshot;
use std::time::{Duration, Instant};

impl Runtime {
    pub(super) fn log(&self, msg: &str) {
        self.publisher.log(msg);
    }

    pub(super) fn emit_state(&mut self, force: bool) {
        let snap = Snapshot {
            screen_on: self.screen_on,
            locked: self.locked,
            multi_window: self.multi_window,
            second_window: self.second_window.clone(),
            foreground: self.last_fg.clone(),
            active: self.active.clone(),
            reason: self.reason.clone(),
            src_pkg: self.src_pkg.clone(),
            scenario: Some(self.scenario.as_label().to_string()),
        };
        if force || snap != self.last_state {
            self.last_state = snap.clone();
            self.publisher.emit(&Event::State { state: snap });
        }
    }

    pub(super) fn emit_decision(
        &self,
        trigger: &str,
        action: &str,
        profile: Option<String>,
        reason: Option<String>,
    ) {
        self.publisher.emit(&Event::Decision {
            trigger: trigger.into(),
            action: action.into(),
            profile,
            reason,
        });
    }

    /// Fresh environment sample: keep it for diagnostics; forward to the app
    /// only when something changed (twice-a-minute silence otherwise).
    pub(super) fn on_env(&mut self, snap: EnvSnapshot) {
        // Evaluate alerts even for an unchanged snapshot: enabling
        // `temp_warn` while the temperature is already above the limit must
        // not wait for some unrelated env field to change.
        let alert = self.alerts.on_env(&snap, self.config.get());
        if snap == self.env {
            if let Some(a) = alert {
                self.emit_alert(a);
            }
            return;
        }
        self.env = snap;
        self.publisher.emit(&Event::Env {
            env: Box::new(self.env.clone()),
        });
        if let Some(a) = alert {
            self.emit_alert(a);
        }
    }

    /// Emits one threshold alert; the app owns the notification channel.
    pub(super) fn emit_alert(&self, alert: super::alerts::Alert) {
        self.log(&format!("alert {}: {}", alert.kind, alert.title));
        self.publisher.emit(&Event::Alert {
            kind: alert.kind,
            title: alert.title,
            body: alert.body,
            notify: alert.notify,
        });
    }

    /// Fast power tick: feed the ring and forward the sample when the Power
    /// screen is watching. A missing current/voltage node still updates the
    /// live sample (status/temperature) but creates no history bucket.
    pub(super) fn on_power(&mut self, tick: PowerTick) {
        // Never attribute a locked/off panel to the last app: the lock screen
        // is not that app's foreground time.
        let pkg = if self.screen_on && !self.locked {
            self.last_real.clone()
        } else {
            None
        };
        // Scenario attribution: screen-off is always sleep; a locked panel is
        // lock screen time even if the observer has not refreshed yet.
        let scenario = if !self.screen_on {
            observer::Scenario::Sleep.as_label()
        } else if self.locked {
            observer::Scenario::Lock.as_label()
        } else {
            self.scenario.as_label()
        };
        let sample = PowerSample::from_reading(
            tick.captured_at_ms,
            tick.reading,
            self.screen_on,
            pkg,
            self.active.clone(),
            Some(scenario.to_string()),
        );
        let bucket = self.power.record(&sample, tick.elapsed_ms);
        if self.power_watch {
            self.publisher.emit(&Event::PowerLive {
                sample: Box::new(sample),
                bucket: bucket.map(Box::new),
            });
        }
    }

    /// Read-only insight result from a short-lived worker thread. No state is
    /// mutated; a failure is logged as a non-fatal `error` event.
    pub(super) fn on_insight(&mut self, payload: InsightPayload) {
        match payload {
            InsightPayload::Wakeups(snapshot) => {
                self.publisher.emit(&Event::Wakeups {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::TopDrain(snapshot) => {
                self.publisher.emit(&Event::TopDrain {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::CpuNow(snapshot) => {
                self.publisher.emit(&Event::CpuNow {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::Cpufreq(snapshot) => {
                self.publisher.emit(&Event::Cpufreq {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::Uid(snapshot) => {
                self.publisher.emit(&Event::Uid {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::Battery(snapshot) => {
                self.publisher.emit(&Event::Battery {
                    snapshot: Box::new(snapshot),
                });
            }
            InsightPayload::Error { kind, message } => {
                self.log(&format!("insight {kind}: {message}"));
                self.publisher.emit_reliable(&Event::Error {
                    msg: format!("insight {kind}: {message}"),
                });
            }
        }
    }

    pub(super) fn on_applied(&mut self, ev: worker::AppliedEvent) {
        if ev.ok {
            if ev.wrote == 0 {
                // Periodic confirmations are silent; a real switch writes.
            } else if ev.watchdog {
                self.log(&format!(
                    "auto-revive: healed {} keys for {}",
                    ev.wrote, ev.profile
                ));
                self.stats.record_heal(ev.wrote);
            } else {
                self.log(&format!(
                    "apply {}: done in {}ms (settle {}ms)",
                    ev.profile, ev.ms, ev.settle_ms
                ));
            }
            // a real switch (not an "in place" confirmation) is history
            if self.active.as_deref() != Some(ev.profile.as_str()) {
                self.stats
                    .record(self.active.as_deref(), &ev.profile, &ev.reason, &self.env);
            }
            self.active = Some(ev.profile.clone());
            self.reason = Some(ev.reason.clone());
            self.src_pkg = ev.src_pkg.clone();
            // Only a confirmed apply counts as reconciled; a failed forced
            // apply must stay eligible for the next startup/periodic re-plan.
            self.reconciled = true;
            self.apply_failures = 0;
            self.apply_backoff_until = None;
        } else {
            self.log(&format!(
                "apply {} failed after retry ({})",
                ev.profile, ev.failed
            ));
            self.reason = Some(format!("apply failed ({})", ev.failed));
            // Re-arm the forced re-plan, but slow a persistent failure down
            // instead of probing the whole device every 15 s forever.
            self.reconciled = false;
            self.apply_failures = self.apply_failures.saturating_add(1);
            let shift = (self.apply_failures - 1).min(4) as u32;
            let secs = 15u64.saturating_mul(1u64 << shift).min(300);
            self.apply_backoff_until = Some(Instant::now() + Duration::from_secs(secs));
        }
        self.publisher.emit(&Event::Applied {
            profile: ev.profile,
            reason: ev.reason,
            src_pkg: ev.src_pkg,
            ok: ev.ok,
            applied: ev.applied,
            wrote: ev.wrote,
            verified: ev.verified,
            failed: ev.failed,
            error: ev.error,
            ms: ev.ms,
            settle_ms: ev.settle_ms,
        });
        // Thermal follows the profile that actually applied (not just the
        // decision); a failed apply leaves the previous target in place.
        let _ = self.sync_tx.send(self.bridge_ctx(self.active.clone()));
        self.emit_state(false);
    }

    /// Service-off restore finished. A successful restore leaves the daemon
    /// in `restoring` state (no further applies/syncs) until the app stops
    /// the service and stdin closes. A failure resumes normal operation so
    /// the user can retry from a live service.
    /// A restore finished but the app wrote `enabled=true` before/while the
    /// restore was running (double-toggle, or a failed OFF confirmation).
    /// The gate is closed again; a final config/set_base/screen event must
    /// be able to resume instead of leaving the daemon inert forever.
    pub(super) fn resume_completed_restore(&mut self) -> bool {
        if !self.restored_complete || !self.config.get().enabled {
            return false;
        }
        self.restored_complete = false;
        self.restoring = false;
        self.bridge.resume();
        self.log("restore: service re-enabled; resuming");
        true
    }

    pub(super) fn on_restored(&mut self, ev: RestoredEvent) {
        let ok = ev.ok;
        if ok {
            if let Some(prev) = self.active.clone() {
                self.stats
                    .record(Some(&prev), "stock", "restore", &self.env);
            }
            self.active = None;
            self.reason = None;
            self.src_pkg = None;
            self.restored_complete = true;
            // A config write that raced the restore (enabled=true) means the
            // service is not actually stopping. Do not latch; remain live.
            if self.config.get().enabled {
                self.resume_completed_restore();
            } else {
                self.restoring = true;
            }
            self.log(&format!(
                "restore: ok=true wrote={} verified={} failed={} holds={:?}",
                ev.wrote, ev.verified, ev.failed, ev.release
            ));
        } else {
            self.restoring = false;
            self.restored_complete = false;
            self.bridge.resume();
            self.log(&format!(
                "restore: ok=false wrote={} verified={} failed={} holds={:?} failed_surfaces={:?}",
                ev.wrote,
                ev.verified,
                ev.failed,
                ev.release,
                ev.release.failures()
            ));
        }
        self.publisher.emit_reliable(&Event::Restored {
            ok,
            wrote: ev.wrote,
            verified: ev.verified,
            failed: ev.failed,
            release: ev.release,
        });
        self.emit_state(false);
        if !self.restoring {
            // A failed restore or a restore that was re-enabled must not wait
            // for the next 15 s tick to return to normal tuning.
            self.evaluate("restore_resume", None);
        }
    }
}
