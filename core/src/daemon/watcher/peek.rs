//! One-shot foreground / split-screen peeks.

use super::*;

pub fn peek_fg() -> Option<String> {
    // A ring-buffer line from up to a minute ago can name the previous app
    // (e.g. YouTube before returning Home). Prefer a very recent line; if
    // none, ask the authoritative activity stack, then fall back to the
    // older line only when dumpsys is unavailable.
    peek_fg_logcat(5.0)
        .or_else(peek_fg_dumpsys)
        .or_else(|| peek_fg_logcat(MAX_PEEK_AGE_S))
}

fn peek_fg_logcat(max_age_s: f64) -> Option<String> {
    let out = crate::platform::run(
        &logcat_bin(),
        &[
            "-b",
            "events",
            "-v",
            "epoch",
            "-d",
            "-s",
            "wm_resume_activity:V",
            "wm_set_resumed_activity:V",
        ],
        std::time::Duration::from_secs(3),
    )?;
    if !out.success() {
        return None;
    }
    let text = out.stdout_lossy();
    let now = now_epoch();
    text.lines()
        .filter_map(parse_fg_line)
        .rfind(|(epoch, _)| is_fresh(*epoch, now) && now - *epoch <= max_age_s)
        .map(|(_, pkg)| pkg)
}

/// One-shot raw `dumpsys window` capture (split panes + floating windows).
/// Blocking, call from a short-lived thread. `None` = probe failed.
pub fn peek_window() -> Option<String> {
    let out = crate::platform::run(
        &dumpsys_bin(),
        &["window"],
        std::time::Duration::from_secs(5),
    )?;
    if !out.success() {
        return None;
    }
    Some(out.stdout_lossy())
}

/// One-shot split-screen probe from an already-captured window dump.
///
/// `dumpsys window` lists each visible task with
/// `mode=split-screen-primary|secondary`. MIUI's `ProcessMonitor` stream
/// does not fire for every split transition (verified 2026-11-20), so the
/// dump is the authoritative source. Callers fetch the text once with
/// [`peek_window`] and derive both the split panes and the floating window
/// (`parse_pinned`) from it.
/// Parse the compact `dumpsys window` task lines:
/// `* Task{... #211 ... A=10155:com.android.chrome ... visible=true mode=split-screen-primary ...}`
pub fn parse_split_panes(text: &str) -> Option<(String, String)> {
    let mut primary = None;
    let mut secondary = None;
    for line in text.lines() {
        if !line.contains("visible=true") {
            continue;
        }
        let slot = if line.contains("mode=split-screen-primary") {
            &mut primary
        } else if line.contains("mode=split-screen-secondary") {
            &mut secondary
        } else {
            continue;
        };
        if slot.is_none() {
            if let Some(pkg) = task_package(line) {
                *slot = Some(pkg);
            }
        }
    }
    match (primary, secondary) {
        // Same-package split (e.g. two Chrome windows) is still dual-pane.
        (Some(p), Some(s)) => Some((p, s)),
        _ => None,
    }
}

fn task_package(line: &str) -> Option<String> {
    let idx = line.find(" A=")?;
    let rest = &line[idx + " A=".len()..];
    let end = rest.find(' ')?;
    let affinity = &rest[..end];
    let pkg = affinity.split_once(':')?.1;
    let pkg = pkg.strip_suffix(".root").unwrap_or(pkg);
    if pkg.is_empty() {
        None
    } else {
        Some(pkg.to_string())
    }
}

/// Foreground package of a visible floating window: a task line with
/// `visible=true mode=pinned` (MIUI floating window / PiP-like surface,
/// device-verified 2026-11-26). `None` = no such visible task.
pub fn parse_pinned(text: &str) -> Option<String> {
    text.lines()
        .filter(|l| l.contains("visible=true") && l.contains("mode=pinned"))
        .find_map(task_package)
}

fn peek_fg_dumpsys() -> Option<String> {
    let out = crate::platform::run(
        &dumpsys_bin(),
        &["activity", "activities"],
        std::time::Duration::from_secs(5),
    )?;
    if !out.success() {
        return None;
    }
    parse_dumpsys_fg(&out.stdout_lossy())
}

/// Parse the resumed activity record from `dumpsys activity activities`.
/// Handles both the split-screen `topResumedActivity=` and the normal
/// `mResumedActivity:` shapes on MIUI 14 / Android 12.
pub fn parse_dumpsys_fg(text: &str) -> Option<String> {
    for key in ["topResumedActivity=", "mResumedActivity:"] {
        for line in text.lines().filter(|l| l.contains(key)) {
            if let Some(pkg) = parse_activity_record(line) {
                return Some(pkg);
            }
        }
    }
    None
}

fn parse_activity_record(line: &str) -> Option<String> {
    const PREFIX: &str = "ActivityRecord{";
    let start = line.find(PREFIX)?;
    let rest = &line[start + PREFIX.len()..];
    let end = rest.find('}')?;
    let token = rest[..end].split_whitespace().find(|t| t.contains('/'))?;
    let pkg = token.split('/').next()?.trim();
    if pkg.is_empty() {
        None
    } else {
        Some(pkg.to_string())
    }
}
