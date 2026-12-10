//! `set_base` command: validate, persist and queue an explicit user tap.

use super::*;
use crate::daemon::config::USER_PROFILES;
use crate::daemon::worker::{self, Work};
use std::time::Instant;

impl Runtime {
    /// Returns `false` only when the caller must break its loop (never —
    /// the on_command contract's only false case is Shutdown); every path
    /// here either applies or reports an `error` event.
    pub(super) fn set_base(&mut self, profile: String) {
        // A completed restore can be followed by a fresh enable; the
        // config write is the usual signal, but an automation tap may
        // arrive first.
        self.resume_completed_restore();
        // A restore is final: ignore user/automation taps until the
        // app either stops the service or a failed restore resumes.
        if self.restoring {
            self.log("set_base: rejected while restore is in progress");
            self.publisher.emit_reliable(&Event::Error {
                msg: "set_base rejected: restore in progress".into(),
            });
            return;
        }
        if !self.config.get().enabled {
            self.log("set_base: rejected while service is disabled");
            self.publisher.emit_reliable(&Event::Error {
                msg: "set_base rejected: service disabled".into(),
            });
            return;
        }
        // validate against the shipped profile set so a bad/tampered
        // value can never reach the engine (or the device).
        if !USER_PROFILES.contains(&profile.as_str()) {
            self.log(&format!("set_base: rejected unknown profile '{profile}'"));
            self.publisher.emit_reliable(&Event::Error {
                msg: format!("set_base rejected: unknown profile '{profile}'"),
            });
            return;
        }
        // the app writes config.json first; force-sync, then apply
        self.config.reload();
        // The base is persisted already. Applying it while the panel
        // is off (automation) or a split/floating layout is visible
        // would tune the wrong state: the arbiter would pick sleep /
        // balance on the next evaluation anyway, and the automation
        // could keep the Game profile + Game thermal for 30 minutes.
        if !self.screen_on || self.multi_window {
            let why = if !self.screen_on {
                "screen off"
            } else {
                "multi-window"
            };
            self.log(&format!("set_base: {profile} saved; deferred while {why}"));
            self.publisher.emit_reliable(&Event::Error {
                msg: format!("base {profile} saved; applies after {why} ends"),
            });
            return;
        }
        self.log(&format!("set_base: {profile}"));
        let job = worker::Job {
            profile,
            reason: "base".into(),
            src_pkg: None,
            used_saver: false,
            queued: Instant::now(),
            // explicit user tap: re-plan even when already active
            force: true,
            watchdog: false,
            sticky: true,
        };
        let _ = self.work_tx.send(Work::Apply(job));
    }
}
