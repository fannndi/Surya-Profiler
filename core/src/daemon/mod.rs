//! Daemon: the stdio JSON-lines service behind `surya-prof serve`.
//!
//! Layer map (read in this order):
//! - `proto.rs`         wire format (Command/Event)
//! - `config.rs`        config.json cache (app-owned file)
//! - `arbiter.rs`       pure decision table
//! - `runtime.rs`       main-loop state emission + applied/restored events
//! - `commands.rs`      command dispatch (IPC + watchers)
//! - `evaluate.rs`      decision point + supervisor timer
//! - `worker.rs`        coalescing apply/restore worker (thread)
//! - `engine_driver.rs` engine adapter (in-process, no `su`)
//! - `settings.rs`      live saver flag via the `settings` CLI
//! - `watcher.rs`       logcat foreground stream + dumpsys peek/probe
//! - `env.rs`           environment sampler thread (read-only telemetry)
//! - `power/`           fast battery/charger sampler + power history
//! - `observer/`        read-only scenario observer (labels power telemetry)
//! - `stats.rs`         transition history (bounded, persisted)
//! - `publisher.rs`     stdout JSON-lines writer thread
//! - `instance.rs`      PID-file single-writer guard
//! - `bridge/`          saver follow + R&D input suspend (holds/restore)
//! - `mod.rs`           this file: state type, constants, threads, main loop
//!
//! Lifecycle: spawned by the app's foreground service with the app's stdio
//! bridged. stdin EOF (app death) or `shutdown` ends the process; a clean
//! exit restores the stock snapshot when a profile is still active.

mod alerts;
mod arbiter;
mod bridge;
mod commands;
mod config;
mod engine_driver;
mod env;
mod evaluate;
mod freq_audit;
mod hibernate;
mod input;
pub mod insight;
mod instance;
mod observer;
mod power;
mod proto;
mod publisher;
mod qos_release;
mod runtime;
mod settings;
mod stats;
mod stune_boost;
#[cfg(test)]
mod test_util;
mod thermal_control;
mod watcher;
mod worker;

pub use bridge::clean_holds;
pub use bridge::cleanup_thermal;
pub use bridge::thermal_files_fix;
pub use bridge::thermal_files_scan;
pub use bridge::thermal_inspect;
pub use bridge::ReleaseReport;
pub use freq_audit::{desired_floors, live_floors};
pub use instance::{claim_instance, ensure_no_daemon, running_pid};
pub use proto::{Command, Event, Snapshot, VERSION};
pub use publisher::Publisher;
pub use stats::StatEntry;

/// Config shape shared with `doctor` (and future tools).
pub use config::{DaemonConfig, SCHEMA as CONFIG_SCHEMA};

use crate::daemon::bridge::{Bridge, SyncCtx};
use crate::daemon::config::ConfigFile;
use crate::daemon::settings::LiveFlags;
use crate::daemon::stats::Stats;
use crate::daemon::watcher::Watcher;
use crate::daemon::worker::{RestoredEvent, Work};
use crate::engine::apply::Store;
use crate::engine::env::EnvSnapshot;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const SUPERVISE_MS: u64 = 3_000; // watcher health / periodic cadence
const PERIODIC_TICKS: u64 = 5; // * SUPERVISE_MS = 15 s re-evaluate cadence
const CONFIG_POLL_MS: u64 = 1_000; // mtime fallback (app also pings)
const SLEEP_DELAY_MS: u64 = 10_000; // screen off -> sleep grace period
/// Debounce foreground switches so a rapid burst of app transitions (e.g.
/// launcher flashes between two registered apps) coalesces into one smooth
/// profile switch instead of back-to-back full applies.
const FG_DEBOUNCE_MS: u64 = 300;
/// A silent logcat stream must not freeze foreground detection forever.
const FG_PROBE_MS: u64 = 60_000;

/// Messages the main loop consumes.
enum Msg {
    Command(Command),
    Applied(worker::AppliedEvent),
    Restored(RestoredEvent),
    StdinClosed,
    /// Raw foreground event from the daemon's own logcat stream.
    Fg(String),
    /// `am_proc_start` event: pre-arm the developer-options spoof before the
    /// app's first activity resumes (process name, `:suffix` stripped).
    ProcStart(String),
    /// Multi-window state from the `dumpsys window` probe.
    Mw {
        active: bool,
        other: Option<String>,
        started: Instant,
        /// Enriched scenario observation (screen-on probes only).
        scene: Option<observer::Observation>,
    },
    /// The `dumpsys window` probe failed (timeout/spawn/parse). A stale
    /// `multi_window=true` must not stick forever.
    MwProbeFailed,
    /// Wake/unlock seed from the daemon's own peek.
    /// `unlock` always re-evaluates; `peek` (stream-down fallback) only
    /// evaluates when the package actually changed.
    Peek {
        pkg: Option<String>,
        trigger: &'static str,
        started: Instant,
        seq: u64,
    },
    /// Fresh environment sample (battery / thermal / GPU busy).
    Env(Box<EnvSnapshot>),
    /// Fresh power sample (fast battery/charger read).
    Power(power::PowerTick),
    /// On-demand read-only insight result.
    Insight(Box<insight::InsightPayload>),
    /// The foreground watcher stream died; the supervisor restarts it.
    WatcherDown,
    /// Worker-owned exit cleanup finished.
    ShutdownDone(worker::ShutdownReport),
}

/// All mutable daemon state — owned by the main loop, no locks.
struct Runtime {
    publisher: Arc<Publisher>,
    work_tx: Sender<Work>,
    /// Bridge sync requests (settings IO happens on the bridge thread).
    sync_tx: Sender<SyncCtx>,
    /// Own sender back (peek/probe threads + watcher restarts).
    tx: Sender<Msg>,
    config: ConfigFile,
    flags: Arc<LiveFlags>,
    bridge: Arc<Bridge>,
    // paths + lifecycle (diag)
    state_dir: PathBuf,
    config_path: PathBuf,
    started: Instant,
    /// Last seen mtime of `state_dir/profiles.json` (app deploy detection).
    profiles_mtime: Option<std::time::SystemTime>,
    /// Cached profile floors: (pack mtime, profile id, floors). The adaptive
    /// QoS tick samples every 3 s — re-reading and re-parsing
    /// `profiles.json` each time was pure disk IO; the floors only change
    /// when the pack changes.
    floor_cache: Option<(
        Option<std::time::SystemTime>,
        String,
        Option<freq_audit::Floors>,
    )>,
    // environment + history
    env: EnvSnapshot,
    stats: Stats,
    /// Power usage ring + all-time peaks (read-only telemetry).
    power: power::PowerHistory,
    /// Latest scenario observation (read-only `daemon/observer`).
    scene_obs: observer::Observation,
    /// Current usage scenario label (read-only classification).
    scenario: observer::Scenario,
    /// Floor regime at the last observation (diagnostics).
    floor_regime: Option<observer::FloorRegime>,
    /// The Power screen is open: forward live samples.
    power_watch: bool,
    /// Screen state shared with the power sampler thread (cadence switch).
    power_screen: Arc<AtomicBool>,
    /// Joinable sampler; stopped before the final history flush on exit.
    power_sampler: power::PowerSampler,
    /// False until the first apply of this daemon run: the startup decision
    /// is forced so a pack update or drift that happened while we were down
    /// is reconciled.
    reconciled: bool,
    /// Auto-revive watchdog counter (3 s supervise ticks).
    watchdog_tick: u64,
    /// Consecutive failed applies and the next allowed retry. A broken pack
    /// must not trigger a full probe/plan every 15 s forever.
    apply_failures: u8,
    apply_backoff_until: Option<Instant>,
    /// Freq floor audit state (external floor drift detection).
    floor_audit: freq_audit::FloorAudit,
    /// Opt-in stale MIUI `cpu_min_freq` release state (episode, backoff,
    /// rolling stats and the adaptive touch quiet window).
    qos_release: qos_release::QosRelease,
    /// Opt-in interaction-scoped stune boost: guards shared to the worker.
    stune_share: Arc<stune_boost::Share>,
    /// The opt-in stune worker is spawned once, lazily.
    stune_spawned: bool,
    /// Thermal-anticipation controller state (Game profile only).
    thermal: thermal_control::ThermalControl,
    /// Shared big-cap modulation (0 = none); the engine applier reads it on
    /// every apply so re-plans keep the modulation.
    mod_cap: Arc<std::sync::atomic::AtomicU32>,
    /// Temperature / screen-off drain threshold state.
    alerts: alerts::AlertState,
    /// True from the service-off restore until exit/failed restore. Blocks
    /// decisions and bridge syncs so nothing re-tunes a restored device.
    restoring: bool,
    /// A restore completed successfully. The gate stays closed until the
    /// app stops the service, but a later `enabled=true` (double-toggle or a
    /// failed OFF confirmation) must be able to resume instead of latching.
    restored_complete: bool,
    // device context
    screen_on: bool,
    locked: bool,
    multi_window: bool,
    second_window: Option<String>,
    /// In-flight `dumpsys window` split probe (never more than one).
    mw_probe: Arc<AtomicBool>,
    /// Consecutive failed split probes; after three, a stale split state is
    /// cleared instead of forcing balance forever.
    mw_failures: u8,
    /// Startup/periodic foreground peek request sequence.
    peek_seq: u64,
    last_seed_seq: u64,
    /// False until a live event or startup peek gives us a real foreground.
    foreground_ready: bool,
    last_fg_probe: Instant,
    /// Deduped raw foreground.
    last_fg: Option<String>,
    /// One-shot pre-arm package from `am_proc_start`.
    prearm: Option<String>,
    /// When the pre-arm was captured; it expires so a missed resume event
    /// cannot hide developer options for an unrelated app indefinitely.
    prearm_at: Option<Instant>,
    /// Last non-transient package.
    last_real: Option<String>,
    /// When the last non-transient live event was accepted. A transient
    /// overlay must not invalidate a peek that found the real app.
    last_real_at: Option<Instant>,
    // decision mirror
    active: Option<String>,
    reason: Option<String>,
    src_pkg: Option<String>,
    // timers (wall-clock epoch ms: monotonic Instant excludes suspend, so a
    // 10 s sleep grace or a 5 min hibernation could stretch across the night)
    sleep_deadline: Option<u64>,
    /// One opt-in hibernation run per screen-off period.
    hibernate_deadline: Option<u64>,
    /// Cancels an in-flight hibernation pass when the screen comes back.
    hibernate_cancel: Arc<AtomicBool>,
    /// Debounce deadline for a pending foreground-switch evaluation.
    fg_debounce: Option<Instant>,
    // watcher
    fg_watcher: Option<Watcher>,
    last_watcher_restart: Instant,
    // event dedupe
    last_state: Snapshot,
}

/// File mtime (None when missing) — deploy/update detection.
fn mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

mod run;
pub use run::run;
