//! Command dispatch: IPC commands and watcher/peek messages.
//!
//! Inherent impl for [`Runtime`](super::Runtime); state lives in `mod.rs`,
//! the decision point in `evaluate.rs`.

mod foreground;
mod set_base;

use super::arbiter;
use super::observer;
use super::proto::{DiagInfo, Watchers};
use super::watcher;
use super::worker::Work;
use super::{Command, Event, Msg, Runtime, SLEEP_DELAY_MS, VERSION};
use std::sync::atomic::Ordering;

/// Log lines handed to the app with every `diag` reply (display only).
const RECENT_LOG_LINES: usize = 120;

/// Lowest advertised CPU OPP per policy (MHz, read-only). The kernel is the
/// authority: a floor below this would never be selected.
fn lowest_opps() -> (Option<u32>, Option<u32>) {
    let one = |policy: u8| {
        crate::engine::probe::read(&format!(
            "/sys/devices/system/cpu/cpufreq/policy{policy}/scaling_available_frequencies"
        ))
        .and_then(|s| s.split_whitespace().next()?.parse::<u32>().ok())
        .map(|khz| khz / 1000)
    };
    (one(0), one(6))
}

impl Runtime {
    pub(super) fn on_command(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Hello => {
                self.log("ipc: hello");
                self.resume_completed_restore();
                self.emit_state(true);
            }
            Command::Ping => self.publisher.emit_reliable(&Event::Pong),
            Command::Shutdown => {
                self.log("ipc: shutdown");
                // Close the gate before the exit restore so a queued bridge
                // sync cannot re-engage a hold while we shut down.
                self.bridge.begin_restore();
                return false;
            }
            Command::ConfigChanged => {
                // explicit hint: force the reload (mtime granularity must
                // never swallow a write)
                if self.config.reload() {
                    self.log("config reloaded");
                    crate::logging::set_level_str(self.config.get().log_level.as_deref());
                }
                if !self.config.get().hibernate_apps || self.config.get().hibernate_pkgs.is_empty()
                {
                    self.hibernate_deadline = None;
                } else if !self.screen_on && self.hibernate_deadline.is_none() {
                    // Enabling hibernation while the panel is already off
                    // must arm a pass; it used to wait for the next screen
                    // off/on cycle.
                    self.schedule_hibernate();
                }
                self.resume_completed_restore();
                if self.config.get().enabled && !self.restoring {
                    // A previously failed stale-hold release or restore leaves
                    // the bridge blocked; a fresh enable must be able to sync.
                    self.bridge.resume();
                }
                // A real foreground app (including Surya Profiler) wins;
                // only a genuine overlay falls back to last_real. This keeps
                // a stale mapped app from overriding the visible app on
                // every app resume (config_changed is sent on each resume).
                let fg = arbiter::decision_foreground(
                    self.last_fg.as_deref(),
                    self.last_real.as_deref(),
                );
                self.evaluate("config", fg);
            }
            Command::Screen { on, locked } => {
                self.resume_completed_restore();
                let was_on = self.screen_on;
                let alert = self.alerts.on_screen(
                    crate::daemon::power::now_ms(),
                    on,
                    self.env.battery_pct,
                    self.env.charging,
                    self.config.get(),
                );
                self.screen_on = on;
                self.locked = locked;
                self.power_screen.store(on, Ordering::Relaxed);
                self.power_sampler.wake();
                if on {
                    // A hibernate pass may be running; stop before its next
                    // `am force-stop` when the user is back.
                    self.hibernate_cancel.store(true, Ordering::Relaxed);
                }
                if !on {
                    self.fg_debounce = None;
                    // A split/floating layout is not visible with the panel
                    // off; don't carry a stale force-Balance into the wake.
                    self.multi_window = false;
                    self.second_window = None;
                    self.schedule_hibernate();
                    if was_on {
                        self.log("screen off");
                    }
                    let sleep_ms = std::env::var("SURYAPROFILER_SLEEP_DELAY_MS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(SLEEP_DELAY_MS);
                    self.sleep_deadline = Some(crate::daemon::power::now_ms() + sleep_ms);
                } else {
                    self.sleep_deadline = None;
                    self.hibernate_deadline = None;
                    if !was_on {
                        self.log("screen on");
                    }
                    if !self.locked {
                        self.peek_now("unlock");
                    }
                }
                // The scenario label follows the panel state immediately
                // (sleep/lock) even before the next observation probe.
                if let Some(a) = alert {
                    self.emit_alert(a);
                }
                self.reclassify();
                self.emit_state(false);
                // screen state changed: re-sync the MIUI saver gate (it is
                // visibility-gated) without waiting for a decision.
                let cfg = self.config.get();
                if cfg.enabled && !self.restoring {
                    let _ = self.sync_tx.send(self.bridge_ctx(self.active.clone()));
                }
                // A wake must leave the sleep profile immediately; waiting
                // for the foreground watcher lets a 12 s supervisor tick keep
                // the screen-on device in the powersave/sleep profile when
                // the foreground package did not change (e.g. our own UI).
                // Screen-off still uses the grace timer below.
                if on {
                    let fg = arbiter::decision_foreground(
                        self.last_fg.as_deref(),
                        self.last_real.as_deref(),
                    );
                    self.evaluate("screen", fg);
                }
            }
            Command::UserPresent => {
                self.resume_completed_restore();
                self.locked = false;
                // USER_PRESENT implies the panel is on. The app sets its own
                // screen dedupe to on and may not resend `screen` when
                // MIUI dropped ACTION_SCREEN_ON; without this the daemon
                // would stay in the sleep profile for the whole session.
                self.screen_on = true;
                self.power_screen.store(true, Ordering::Relaxed);
                self.power_sampler.wake();
                self.hibernate_cancel.store(true, Ordering::Relaxed);
                self.sleep_deadline = None;
                self.hibernate_deadline = None;
                self.fg_debounce = None;
                self.peek_now("unlock");
                self.peek_mw_now();
                self.reclassify();
                self.emit_state(false);
                let cfg = self.config.get();
                if cfg.enabled && !self.restoring {
                    let _ = self.sync_tx.send(self.bridge_ctx(self.active.clone()));
                }
                // The panel is on and the keyguard is gone; re-evaluate now
                // so a mapped app (or the base) replaces the sleep profile
                // even when the foreground package is unchanged. The override
                // resolves a true overlay (SystemUI) to the app underneath —
                // the same contract as the config path (rule 5).
                let fg = arbiter::decision_foreground(
                    self.last_fg.as_deref(),
                    self.last_real.as_deref(),
                );
                self.evaluate("unlock", fg);
            }
            Command::Fg { pkg } => self.on_fg(pkg),
            Command::SetBase { profile } => {
                self.set_base(profile);
            }
            Command::Restore => {
                // Service off = true stock restore. Close the bridge gate and
                // block decisions immediately; a failed restore resumes.
                self.restoring = true;
                self.restored_complete = false;
                self.hibernate_deadline = None;
                self.bridge.begin_restore();
                self.log("ipc: restore (service off)");
                let _ = self.work_tx.send(Work::Restore);
            }
            Command::Diag => {
                let (storage_life, storage_eol) = crate::engine::env::storage_health();
                let profile_floors = self
                    .active
                    .as_deref()
                    .and_then(|id| super::freq_audit::desired_floors(&self.state_dir, id));
                let msm_floors = observer::read_floors();
                let lowest = lowest_opps();
                let diag = DiagInfo {
                    version: VERSION,
                    pid: std::process::id(),
                    uptime_s: self.started.elapsed().as_secs(),
                    state_dir: self.state_dir.display().to_string(),
                    config_path: self.config_path.display().to_string(),
                    config: self.config.get().clone(),
                    env: self.env.clone(),
                    screen_on: self.screen_on,
                    locked: self.locked,
                    multi_window: self.multi_window,
                    foreground: self.last_fg.clone(),
                    active: self.active.clone(),
                    reason: self.reason.clone(),
                    scenario: Some(self.scenario.as_label().to_string()),
                    floor_regime: self.floor_regime.map(|r| r.as_label().to_string()),
                    profile_floor_little_mhz: profile_floors.map(|f| f.little_khz / 1000),
                    profile_floor_big_mhz: profile_floors.map(|f| f.big_khz / 1000),
                    msm_floor_little_mhz: msm_floors.map(|f| f.little_khz / 1000),
                    msm_floor_big_mhz: msm_floors.map(|f| f.big_khz / 1000),
                    lowest_opp_little_mhz: lowest.0,
                    lowest_opp_big_mhz: lowest.1,
                    watchers: Watchers {
                        fg: self
                            .fg_watcher
                            .as_mut()
                            .map(|w| w.is_alive())
                            .unwrap_or(false),
                    },
                    holds: self.bridge.holds_info(),
                    stats_len: self.stats.entries.len(),
                    thermal_events: crate::engine::thermal_log::load_recent(
                        &crate::engine::env::default_root(),
                        12,
                    ),
                    miui_sp_game: self
                        .last_fg
                        .as_deref()
                        .map(crate::engine::thermal_scenario::is_miui_sp_game),
                    storage_life,
                    storage_eol,
                    recent_logs: crate::logging::recent(RECENT_LOG_LINES),
                };
                self.publisher.emit_reliable(&Event::Diag {
                    diag: Box::new(diag),
                });
            }
            Command::Stats => {
                self.publisher.emit_reliable(&Event::Stats {
                    entries: self.stats.entries.clone(),
                    heals_total: Some(self.stats.heals_total),
                    heals_last_t: Some(self.stats.heals_last_t),
                    heals_last_keys: Some(self.stats.heals_last_keys),
                });
            }
            Command::Power { watch, window_s } => {
                self.power_watch = watch;
                if watch {
                    let window_s = window_s.unwrap_or(crate::daemon::power::DEFAULT_WINDOW_S);
                    let snapshot = self.power.snapshot(window_s);
                    self.publisher.emit_reliable(&Event::Power {
                        snapshot: Box::new(snapshot),
                    });
                }
            }
            Command::Insight { kind, mark } => {
                self.log(&format!("ipc: insight {kind} mark={mark}"));
                super::insight::spawn(kind, mark, self.state_dir.clone(), self.tx.clone());
            }
            Command::PowerClear => match self.power.clear() {
                Ok(()) => {
                    self.log("power: history cleared");
                    let snapshot = self.power.snapshot(crate::daemon::power::DEFAULT_WINDOW_S);
                    self.publisher.emit_reliable(&Event::Power {
                        snapshot: Box::new(snapshot),
                    });
                }
                Err(e) => {
                    self.log(&format!("power: history clear failed: {e}"));
                    self.publisher.emit_reliable(&Event::Error {
                        msg: format!("power history clear failed: {e}"),
                    });
                }
            },
        }
        true
    }
}
