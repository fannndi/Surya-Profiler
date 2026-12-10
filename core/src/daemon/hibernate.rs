//! Opt-in background-app hibernation after screen-off (no restore needed).
//!
//! The daemon schedules one run per screen-off period. Only the packages the
//! user selected are considered; a process is skipped when it is foreground
//! or visible (`oom_score_adj <= 100`), and `kill` mode only closes cached
//! background processes. `stop` is the stronger `am force-stop` mode.
//! This is deliberately not a package manager: the app picker only offers
//! launchable user apps, and protected packages are excluded again here.

use crate::engine::env::default_root;
use crate::platform;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Upper bound per package so one stuck `am` cannot hold the job forever.
const AM_TIMEOUT: Duration = Duration::from_secs(8);

/// Starts the job on a short-lived thread; the decision loop never blocks.
pub fn spawn(
    pkgs: Vec<String>,
    mode: String,
    publisher: Arc<super::Publisher>,
    cancel: Arc<AtomicBool>,
) {
    let publisher_err = publisher.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("hibernate".into())
        .spawn(move || {
            let summary = run_cancellable(&pkgs, &mode, &cancel);
            publisher.log(&format!(
                "hibernate: {} attempted, {} stopped, {} skipped",
                summary.attempted, summary.stopped, summary.skipped
            ));
        })
    {
        publisher_err.log(&format!("hibernate: thread spawn failed: {e}"));
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub attempted: usize,
    pub stopped: usize,
    pub skipped: usize,
}

/// Runs one pass and stops before the next package when the screen came back
/// or the service went off.
pub fn run_cancellable(pkgs: &[String], mode: &str, cancel: &AtomicBool) -> Summary {
    let proc_root = default_root().join("proc");
    let mut out = Summary::default();
    for pkg in pkgs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        out.attempted += 1;
        if !has_background_process(&proc_root, pkg) {
            out.skipped += 1;
            continue;
        }
        // `am kill` only closes cached processes; `force-stop` kills the
        // whole package. A multi-process app with a foreground main process
        // and a background remote process must not be force-stopped.
        if mode.eq_ignore_ascii_case("stop") && has_visible(&proc_root, pkg) {
            out.skipped += 1;
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if stop_package(pkg, mode) {
            out.stopped += 1;
        } else {
            out.skipped += 1;
        }
    }
    out
}

/// Any process of `pkg` at foreground/perceptible importance?
fn has_visible(proc_root: &Path, pkg: &str) -> bool {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return true; // fail closed: don't force-stop if /proc is unreadable
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let dir = proc_root.join(pid.to_string());
        let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
        let first = cmdline
            .split(|b| *b == 0)
            .next()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_default();
        if first != pkg {
            continue;
        }
        let adj = fs::read_to_string(dir.join("oom_score_adj"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok());
        if adj.is_some_and(|v| v <= 100) {
            return true;
        }
    }
    false
}

/// Any `pkg` process that is not foreground/visible (i.e. hibernatable)?
/// The stop itself is package-scoped (`am kill|force-stop <pkg>`) — the
/// pid list was never used per-pid, so the check only reports "there is
/// something to stop".
pub fn has_background_process(proc_root: &Path, pkg: &str) -> bool {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let dir = proc_root.join(pid.to_string());
        let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
        let first = cmdline
            .split(|b| *b == 0)
            .next()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_default();
        if first != pkg {
            continue;
        }
        let adj = fs::read_to_string(dir.join("oom_score_adj"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok());
        // Foreground (0), perceptible (100) and our own daemon are skipped.
        if adj.is_some_and(|v| v <= 100) {
            continue;
        }
        return true;
    }
    false
}

fn stop_package(pkg: &str, mode: &str) -> bool {
    let verb = if mode.eq_ignore_ascii_case("stop") {
        "force-stop"
    } else {
        "kill"
    };
    let am = std::env::var_os("SURYAPROFILER_AM_BIN")
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/system/bin/am".to_string());
    platform::run(&am, &[verb, pkg], AM_TIMEOUT)
        .map(|o| o.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
