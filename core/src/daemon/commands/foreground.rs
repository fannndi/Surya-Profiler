//! Foreground/peek plumbing (inherent impl for `Runtime`).

use super::*;
use std::time::{Duration, Instant};

impl Runtime {
    /// `am_proc_start`: pre-arm the developer-options spoof before the app's
    /// first activity resumes. The actual profile decision still waits for
    /// the `wm_resume_activity` event/debounce.
    pub(crate) fn on_proc_start(&mut self, pkg: String) {
        let cfg = self.config.get();
        if !cfg.enabled
            || !cfg.dynamic
            || !cfg.hide_dev_options
            || !cfg.dev_hide_apps.contains(&pkg)
            || !self.screen_on
            || self.locked
            || self.multi_window
        {
            return;
        }
        self.prearm = Some(pkg);
        self.prearm_at = Some(Instant::now());
        let _ = self.sync_tx.send(self.bridge_ctx(self.active.clone()));
    }

    /// Foreground package event (the daemon's own watcher).
    pub(crate) fn on_fg(&mut self, pkg: String) {
        self.resume_completed_restore();
        self.foreground_ready = true;
        let now = Instant::now();
        if !arbiter::is_transient(Some(&pkg)) {
            self.last_real = Some(pkg.clone());
            self.last_real_at = Some(now);
            self.prearm = None;
            self.prearm_at = None;
        }
        if self.last_fg.as_deref() == Some(pkg.as_str()) {
            return;
        }
        // A launch boost outlasts the launch; arm the opt-in QoS-release
        // burst window so it is released right after it settles.
        if self.screen_on && !self.locked {
            self.qos_release_launch(&pkg);
        }
        self.last_fg = Some(pkg);
        self.reclassify();
        self.emit_state(false);
        // A split transition may not produce a foreground event; probe the
        // authoritative window stack on every real foreground change while
        // the panel is visible. Screen-off clears split state separately.
        if self.screen_on && !self.locked {
            self.peek_mw_now();
        }
        if self.screen_on && !self.locked {
            // Debounce: a rapid burst of foreground events (launcher flashes
            // between two registered apps) coalesces into one smooth switch.
            let debounce = std::env::var("SURYAPROFILER_DEBOUNCE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(crate::daemon::FG_DEBOUNCE_MS);
            self.fg_debounce = Some(Instant::now() + Duration::from_millis(debounce));
        }
    }

    /// Wake/unlock seed from the daemon's own peek (None = nothing found).
    /// `triggers`: "unlock" always evaluates (wake re-asserts the decision);
    /// "peek" (stream-down fallback) only evaluates when the package changed.
    pub(crate) fn on_seed(
        &mut self,
        peeked: Option<String>,
        trigger: &str,
        started: Instant,
        seq: u64,
    ) {
        if seq <= self.last_seed_seq {
            self.log("seed: stale peek ignored (older request completed)");
            return;
        }
        self.last_seed_seq = seq;
        self.foreground_ready = true;
        if self.last_real_at.is_some_and(|live| started < live) {
            self.log("seed: stale peek ignored (a real live event arrived)");
            return;
        }
        // A real peeked app (including Surya Profiler) is authoritative;
        // only an overlay falls back to the app underneath.
        let best = arbiter::decision_foreground(peeked.as_deref(), self.last_real.as_deref());
        self.log(&format!("seed: peeked={peeked:?} best={best:?}"));
        let changed = best.is_some() && best != self.last_real;
        if let Some(b) = best {
            // The seeded app is the daemon's best real foreground; keep the
            // saver follow (which reads last_real) in sync after wake/restart.
            self.last_real = Some(b.clone());
            self.last_fg = Some(b);
        }
        self.emit_state(false);
        if trigger == "startup" || trigger == "unlock" || changed {
            self.evaluate(trigger, None);
        }
    }

    /// Multi-window state change from the `dumpsys window` probe.
    pub(crate) fn on_mw(
        &mut self,
        active: bool,
        other: Option<String>,
        started: Instant,
        scene: Option<observer::Observation>,
    ) {
        self.mw_failures = 0;
        if !self.screen_on {
            // A probe can finish after the screen went off; the snapshot is
            // not a visible split. Keep the scene (sleep classification) but
            // never resurrect force-Balance from it.
            if let Some(scene) = scene {
                self.update_scene(scene);
            }
            if self.multi_window || self.second_window.is_some() {
                self.multi_window = false;
                self.second_window = None;
                self.emit_state(false);
            }
            return;
        }
        if self.last_real_at.is_some_and(|live| started < live) {
            self.log("mw: stale split probe ignored (a real live event arrived)");
            return;
        }
        if let Some(scene) = scene {
            self.update_scene(scene);
        }
        if self.multi_window != active || self.second_window != other {
            self.multi_window = active;
            self.second_window = other.clone();
            let msg = if active {
                format!("multi-window ON ({})", other.unwrap_or_default())
            } else {
                "multi-window off".into()
            };
            self.log(&format!("bridge: {msg}"));
            self.emit_state(false);
            self.evaluate("multiwindow", None);
        }
        // The scene label also depends on split state; the observation may
        // not have changed while the layout did.
        self.reclassify();
    }

    /// A failed split probe. Three consecutive failures are enough to clear
    /// a stale `multi_window`; otherwise a persistent `dumpsys` failure would
    /// force Balance (and disable saver/dev-options/affinity) forever.
    pub(crate) fn on_mw_failed(&mut self) {
        self.mw_failures = self.mw_failures.saturating_add(1);
        if self.mw_failures >= 3 && self.multi_window {
            self.multi_window = false;
            self.second_window = None;
            self.log("bridge: split probe failed 3×; clearing stale multi-window");
            self.emit_state(false);
            self.evaluate("multiwindow", None);
        }
    }

    /// Stores a fresh observation and re-runs the (pure) classification.
    pub(crate) fn update_scene(&mut self, obs: observer::Observation) {
        self.floor_regime = obs.floors.map(|f| observer::floor_regime(&f));
        self.scene_obs = obs;
        self.reclassify();
    }

    /// Re-runs the pure scenario classification from current world state.
    /// Called on observations, screen/lock changes and foreground changes.
    pub(crate) fn reclassify(&mut self) {
        let prev = self.scenario;
        let next = observer::classify(observer::Scene {
            screen_on: self.screen_on,
            locked: self.locked,
            split: self.multi_window,
            fg: self.last_real.as_deref(),
            game_mapped: self.game_mapped_now(),
            obs: &self.scene_obs,
        });
        if next != prev {
            self.scenario = next;
            self.log(&format!(
                "observer: {} -> {} (sconfig base {:?}, media {:?}, split {}, pinned {:?})",
                prev.as_label(),
                next.as_label(),
                self.scene_obs.sconfig_base,
                self.scene_obs.media_playing_pkg,
                self.multi_window,
                self.scene_obs.pinned,
            ));
            self.emit_state(false);
        }
    }

    /// True when the real foreground app is mapped to the Game profile.
    fn game_mapped_now(&self) -> bool {
        let Some(fg) = self.last_real.as_deref() else {
            return false;
        };
        self.config
            .get()
            .effective_app_map()
            .get(fg)
            .map(String::as_str)
            == Some("game")
    }

    /// One-shot split-screen probe on a short thread (never blocks the main
    /// loop). At most one in flight; the thread clears the flag on exit.
    /// Screen-on probes also enrich the message with a read-only scenario
    /// observation (floating window, media session, sconfig, floors).
    pub(crate) fn peek_mw_now(&mut self) {
        if self.mw_probe.swap(true, Ordering::AcqRel) {
            return;
        }
        let tx = self.tx.clone();
        let flag = self.mw_probe.clone();
        let enrich = self.screen_on && !self.locked;
        let tx_failed = self.tx.clone();
        let spawn = std::thread::Builder::new()
            .name("mw-probe".into())
            .spawn(move || {
                let started = Instant::now();
                let Some(text) = watcher::peek_window() else {
                    flag.store(false, Ordering::Release);
                    let _ = tx.send(Msg::MwProbeFailed);
                    return;
                };
                let scene = enrich.then(|| {
                    let pinned = watcher::parse_pinned(&text);
                    observer::observe(pinned)
                });
                flag.store(false, Ordering::Release);
                let msg = match watcher::parse_split_panes(&text) {
                    Some((_primary, secondary)) => Msg::Mw {
                        active: true,
                        other: Some(secondary),
                        started,
                        scene,
                    },
                    None => Msg::Mw {
                        active: false,
                        other: None,
                        started,
                        scene,
                    },
                };
                let _ = tx.send(msg);
            });
        if spawn.is_err() {
            self.mw_probe.store(false, Ordering::Release);
            let _ = tx_failed.send(Msg::MwProbeFailed);
        }
    }

    /// One-shot foreground peek on a short thread (never blocks the loop).
    pub(crate) fn peek_now(&mut self, trigger: &'static str) {
        self.peek_seq = self.peek_seq.saturating_add(1);
        let seq = self.peek_seq;
        self.last_fg_probe = Instant::now();
        let tx = self.tx.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("peek".into())
            .spawn(move || {
                let started = Instant::now();
                let pkg = watcher::peek_fg();
                let _ = tx.send(Msg::Peek {
                    pkg,
                    trigger,
                    started,
                    seq,
                });
            })
        {
            self.log(&format!("foreground peek spawn failed: {e}"));
        }
    }
}
