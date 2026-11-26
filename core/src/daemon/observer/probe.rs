//! Read-only probes for the scenario observer.
//!
//! `dumpsys media_session` parse + `msm_performance` floor read. The pinned
//! (floating window) parser lives with the other `dumpsys window` parsers in
//! `watcher::peek` because it reads the same dump; everything here is
//! fixture-tested and never writes anything.

use super::{Floors, Observation};

/// Media session state for classification: the playing session's owner
/// package plus the active audio-playback packages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaState {
    pub playing_pkg: Option<String>,
    pub audio: Vec<String>,
}

/// One-shot `dumpsys media_session` probe. Blocking; call from a short-lived
/// thread. `None` = the probe failed.
pub fn peek_media() -> Option<MediaState> {
    let out = crate::platform::run(
        &crate::daemon::watcher::dumpsys_bin(),
        &["media_session"],
        std::time::Duration::from_secs(5),
    )?;
    if !out.success() {
        return None;
    }
    Some(parse_media_session(&out.stdout_lossy()))
}

/// Parses `dumpsys media_session` on MIUI 14 / Android 12.
///
/// Playing sessions announce `state=PlaybackState {state=3, ...}` under a
/// session header naming their package (`Media button session is
/// com.google.android.youtube/...`). Short-form players may never publish a
/// session; the "Audio playback" section instead lists active uids as
/// `uid=10163 packages=com.ss.android.ugc.trill` (device-verified
/// 2026-11-26).
pub fn parse_media_session(text: &str) -> MediaState {
    let mut out = MediaState::default();
    let mut current_pkg: Option<String> = None;
    let mut in_audio = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(pkg) = session_owner(line) {
            current_pkg = Some(pkg);
        }
        if line.contains("state=PlaybackState {state=3") {
            if let Some(pkg) = &current_pkg {
                // Last playing session wins (most recent in the dump).
                out.playing_pkg = Some(pkg.clone());
            }
        }
        if line.contains("Audio playback") {
            in_audio = true;
            continue;
        }
        if in_audio {
            if line.contains("Media session config") {
                in_audio = false;
            } else if let Some(pkgs) = audio_playback_packages(line) {
                out.audio.extend(pkgs);
            }
        }
    }
    out
}

/// Session-owner lines: `... session is <pkg>/<desc> (userId=0)` or the
/// record line `  <desc> <pkg>/<desc> (userId=0)`.
fn session_owner(line: &str) -> Option<String> {
    let idx = line.find(" is ")?;
    let rest = line[idx + 4..].trim_start();
    let end = rest.find(' ')?;
    let token = &rest[..end];
    let pkg = token.split('/').next()?;
    is_package(pkg).then(|| pkg.to_string())
}

/// `uid=<n> packages=a,b` lines in the Audio playback section.
fn audio_playback_packages(line: &str) -> Option<Vec<String>> {
    if !line.starts_with("uid=") {
        return None;
    }
    let idx = line.find("packages=")?;
    let rest = line[idx + "packages=".len()..].trim();
    let pkgs: Vec<String> = rest
        .split(',')
        .map(str::trim)
        .filter(|p| is_package(p))
        .map(str::to_string)
        .collect();
    (!pkgs.is_empty()).then_some(pkgs)
}

/// A bare package token (dotted identifier, no spaces).
fn is_package(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        && s.contains('.')
}

/// Parses `msm_performance`'s `cpu_min_freq` ("0:1248000 1:1248000 ...").
/// `little` = cpu0, `big` = the highest value in cpu4..7. `None` = unreadable
/// or malformed (the observer degrades, it never fabricates a regime).
pub fn parse_cpu_min_freq(text: &str) -> Option<Floors> {
    let mut little = None;
    let mut big = None;
    for token in text.split_whitespace() {
        let (cpu, khz) = token.split_once(':')?;
        let cpu: usize = cpu.parse().ok()?;
        let khz: u32 = khz.parse().ok()?;
        if cpu == 0 {
            little = Some(khz);
        } else if (4..=7).contains(&cpu) {
            big = Some(big.map_or(khz, |b: u32| b.max(khz)));
        }
    }
    Some(Floors {
        little_khz: little?,
        big_khz: big?,
    })
}

/// Live floor read (root-relative like every other probe read).
pub fn read_floors() -> Option<Floors> {
    let text = crate::engine::probe::read("/sys/module/msm_performance/parameters/cpu_min_freq")?;
    parse_cpu_min_freq(&text)
}

/// One enriched observation from all cheap read-only sources.
pub fn observe(pinned: Option<String>) -> Observation {
    let media = peek_media().unwrap_or_default();
    Observation {
        pinned,
        media_playing_pkg: media.playing_pkg,
        audio_playback: media.audio,
        sconfig_base: super::read_sconfig_base(),
        floors: read_floors(),
    }
}
