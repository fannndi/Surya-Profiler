//! Keep Wi-Fi on while the screen is off (opt-in, no restore needed).
//!
//! The state is captured at the screen-off transition: only a Wi-Fi that the
//! user had ON at that moment is re-enabled if the ROM switches it off. If
//! the user turns Wi-Fi off themselves while the screen is off, the capture
//! already says OFF and nothing is fought. Airplane mode is always respected.
//! Nothing is written to sysfs; only `svc wifi` / `cmd wifi` is used.
//!
//! Threading: `plan` is a pure state-machine step (runs under the bridge
//! Mutex); `execute` is the heavy IO (up to ~11 s of spawns + settles) and
//! runs WITHOUT the Mutex; `apply` writes the outcome back. The caller in
//! `lifecycle.rs` re-checks the restore gate before `apply`.

use super::SyncCtx;
use crate::daemon::settings;
use crate::logging::{self, Level};
use crate::platform;
use std::time::{Duration, Instant};

const RETRY_AFTER: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(15);
const MAX_FAILURES: u8 = 3;

#[derive(Debug, Default)]
pub(crate) struct WifiState {
    screen_off: bool,
    was_on: bool,
    last_check: Option<Instant>,
    last_attempt: Option<Instant>,
    failures: u8,
}

/// What this tick wants, decided without device IO.
#[derive(Debug, PartialEq)]
pub(crate) enum WifiAction {
    /// First screen-off tick: capture the live Wi-Fi state.
    Capture,
    /// The periodic verify: re-enable when needed (heavy IO).
    Reenable,
    /// Nothing to do.
    None,
}

/// The result of the IO for a planned action.
#[derive(Debug, PartialEq)]
pub(crate) enum WifiOutcome {
    Captured(bool),
    AlreadyOn,
    Skipped,
    Enabled,
    Failed,
    None,
}

/// Pure state-machine step (no device IO).
pub(crate) fn plan(st: &mut WifiState, ctx: &SyncCtx) -> WifiAction {
    if !ctx.wifi_keep {
        *st = WifiState::default();
        return WifiAction::None;
    }
    if ctx.screen_on {
        *st = WifiState::default();
        return WifiAction::None;
    }
    if !st.screen_off {
        st.screen_off = true;
        return WifiAction::Capture;
    }
    if !st.was_on || st.failures >= MAX_FAILURES {
        return WifiAction::None;
    }
    let now = Instant::now();
    if st
        .last_check
        .is_some_and(|last| now.duration_since(last) < CHECK_EVERY)
    {
        return WifiAction::None;
    }
    st.last_check = Some(now);
    if st
        .last_attempt
        .is_some_and(|last| now.duration_since(last) < RETRY_AFTER)
    {
        return WifiAction::None;
    }
    WifiAction::Reenable
}

/// The IO for a planned action. Runs WITHOUT the bridge state Mutex: the
/// re-enable path can block ~11 s (two 5 s spawns + settle sleeps), which
/// must not stall the other surfaces or the diagnostics `try_lock`.
pub(crate) fn execute(action: &WifiAction) -> WifiOutcome {
    match action {
        WifiAction::None => WifiOutcome::None,
        WifiAction::Capture => {
            WifiOutcome::Captured(settings::read_bool("global", "wifi_on").unwrap_or(false))
        }
        WifiAction::Reenable => {
            if settings::read_bool("global", "airplane_mode_on") == Some(true) {
                return WifiOutcome::Skipped;
            }
            if settings::read_bool("global", "wifi_on") == Some(true) {
                return WifiOutcome::AlreadyOn;
            }
            if enable_wifi() {
                WifiOutcome::Enabled
            } else {
                WifiOutcome::Failed
            }
        }
    }
}

/// Applies the outcome to the state machine. Returns false: this surface has
/// no persisted hold and no device value to restore.
pub(crate) fn apply(st: &mut WifiState, action: &WifiAction, outcome: WifiOutcome) -> bool {
    match (action, outcome) {
        (WifiAction::Capture, WifiOutcome::Captured(on)) => {
            st.was_on = on;
            false
        }
        (WifiAction::Reenable, WifiOutcome::AlreadyOn) => {
            st.failures = 0;
            false
        }
        (WifiAction::Reenable, WifiOutcome::Enabled) => {
            st.failures = 0;
            st.last_attempt = Some(Instant::now());
            logging::write(Level::Info, "wifi", "Wi-Fi re-enabled while screen-off");
            false
        }
        (WifiAction::Reenable, WifiOutcome::Failed) => {
            st.failures = st.failures.saturating_add(1);
            st.last_attempt = Some(Instant::now());
            logging::write(Level::Warn, "wifi", "Wi-Fi keep could not re-enable Wi-Fi");
            false
        }
        _ => false,
    }
}

fn enable_wifi() -> bool {
    let svc = std::env::var_os("SURYAPROFILER_SVC_BIN")
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/system/bin/svc".to_string());
    let cmd = std::env::var_os("SURYAPROFILER_CMD_BIN")
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/system/bin/cmd".to_string());
    let _ = platform::run(&svc, &["wifi", "enable"], Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(300));
    if settings::read_bool("global", "wifi_on") == Some(true) {
        return true;
    }
    let _ = platform::run(
        &cmd,
        &["wifi", "set-wifi-enabled", "enabled"],
        Duration::from_secs(5),
    );
    std::thread::sleep(Duration::from_millis(300));
    settings::read_bool("global", "wifi_on") == Some(true)
}

#[cfg(test)]
mod tests;
