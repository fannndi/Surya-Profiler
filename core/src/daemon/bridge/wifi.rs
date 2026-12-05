//! Keep Wi-Fi on while the screen is off (opt-in, no restore needed).
//!
//! The state is captured at the screen-off transition: only a Wi-Fi that the
//! user had ON at that moment is re-enabled if the ROM switches it off. If
//! the user turns Wi-Fi off themselves while the screen is off, the capture
//! already says OFF and nothing is fought. Airplane mode is always respected.
//! Nothing is written to sysfs; only `svc wifi` / `cmd wifi` is used.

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

/// Reconciles the keeper. Returns false: this surface has no persisted hold
/// and no device value to restore.
pub(crate) fn sync(st: &mut WifiState, ctx: &SyncCtx) -> bool {
    if !ctx.wifi_keep {
        *st = WifiState::default();
        return false;
    }
    if ctx.screen_on {
        *st = WifiState::default();
        return false;
    }
    if !st.screen_off {
        st.screen_off = true;
        st.was_on = settings::read_bool("global", "wifi_on").unwrap_or(false);
        return false;
    }
    if !st.was_on || st.failures >= MAX_FAILURES {
        return false;
    }
    let now = Instant::now();
    if st
        .last_check
        .is_some_and(|last| now.duration_since(last) < CHECK_EVERY)
    {
        return false;
    }
    st.last_check = Some(now);
    if settings::read_bool("global", "airplane_mode_on") == Some(true) {
        return false;
    }
    if settings::read_bool("global", "wifi_on") == Some(true) {
        st.failures = 0;
        return false;
    }
    if st
        .last_attempt
        .is_some_and(|last| now.duration_since(last) < RETRY_AFTER)
    {
        return false;
    }
    st.last_attempt = Some(now);
    if enable_wifi() {
        st.failures = 0;
        logging::write(Level::Info, "wifi", "Wi-Fi re-enabled while screen-off");
    } else {
        st.failures = st.failures.saturating_add(1);
        logging::write(Level::Warn, "wifi", "Wi-Fi keep could not re-enable Wi-Fi");
    }
    false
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
