//! sysfs I/O for the stune boost worker (root daemon writes).

use super::BOOST_PATH;
use crate::engine::probe;

/// Live top-app boost level; `None` when the node is unreadable.
pub fn read_level() -> Option<u32> {
    probe::read(BOOST_PATH)?.trim().parse::<u32>().ok()
}

/// Writes only on mismatch (the live value is the dedup). Returns
/// `Ok(true)` when a write happened, `Ok(false)` when the value already
/// matched, and the error otherwise.
pub fn ensure_level(want: u32) -> Result<bool, String> {
    if read_level() == Some(want) {
        return Ok(false);
    }
    crate::engine::probe::write(BOOST_PATH, &format!("{want}\n"))?;
    match read_level() {
        Some(v) if v == want => Ok(true),
        other => Err(format!(
            "{BOOST_PATH} read-back is {other:?}, wanted {want}"
        )),
    }
}

/// Engagement level from the env (host tuning; clamped to the kernel range).
pub fn level_from_env() -> u32 {
    env_u64(
        "SURYAPROFILER_STUNE_BOOST_LEVEL",
        u64::from(super::DEFAULT_LEVEL),
    )
    .clamp(1, 100) as u32
}

/// Poll cadence from the env (host tuning).
pub fn poll_ms() -> u64 {
    env_u64("SURYAPROFILER_STUNE_POLL_MS", 250).max(50)
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
