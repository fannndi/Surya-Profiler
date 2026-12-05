//! Read-only touch activity from the touchscreen IRQ counter.
//!
//! `/proc/interrupts` exposes the per-CPU interrupt counts. On surya the
//! touch controller is the `NVT-ts` line (verified 2026-12-06); any change
//! in the sum means the user touched the panel. This is a cheap,
//! dependency-free signal for the adaptive QoS release: it never reads
//! `/dev/input`, never grabs the device and never injects an event.
//!
//! Missing/malformed data returns `None`; the caller falls back to the safe
//! 60 s grace rather than releasing blindly.

/// Path is rooted through `engine::probe` (fake tree in host tests).
pub const INTERRUPTS: &str = "/proc/interrupts";
/// Touchscreen IRQ line name on surya (sm6150, NVT controller).
pub const TOUCH_IRQ: &str = "NVT-ts";

/// Read and sum the live touchscreen IRQ counts.
pub fn read_touch_count() -> Option<u64> {
    let text = crate::engine::probe::read(INTERRUPTS)?;
    parse_touch_count(&text)
}

/// Sum the per-CPU counts of the first line carrying `NVT-ts`.
///
/// The header (`CPU0 CPU1 ...`) defines how many numeric columns follow the
/// IRQ number; the rest of the line (`msmgpio-dc 9 Edge NVT-ts`) is ignored.
pub fn parse_touch_count(text: &str) -> Option<u64> {
    let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
    let header = lines.next()?;
    let ncpu = header
        .split_whitespace()
        .filter(|t| t.starts_with("CPU"))
        .count();
    if ncpu == 0 {
        return None;
    }
    for line in lines {
        if line.split_whitespace().last() != Some(TOUCH_IRQ) {
            continue;
        }
        let mut it = line.split_whitespace();
        let _irq = it.next()?; // "249:"
        let mut sum = 0u64;
        for _ in 0..ncpu {
            sum = sum.saturating_add(it.next()?.parse::<u64>().ok()?);
        }
        return Some(sum);
    }
    None
}

#[cfg(test)]
mod tests;
