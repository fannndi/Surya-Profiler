//! Read-only scenario observer (telemetry only — never writes a node).
//!
//! Classifies what the screen is being used for — sleep, lock screen, split
//! screen, floating window, game, video, short-form video, navigation,
//! browsing or plain screen-on — without owning any of it: MIUI keeps its
//! PowerKeeper scenarios, thermal yields, floors and boosts. The labels only
//! attach to Power history buckets so usage per scenario becomes measurable
//! (open question 18: "measure first, optimize later").
//!
//! Sources (all read-only, probed with the split-screen cadence):
//! - `dumpsys window` (already fetched for the split probe): a visible
//!   `mode=pinned` task is MIUI's floating window (PiP-like surface,
//!   device-verified 2026-11-26 with a YouTube Shorts float).
//! - `dumpsys media_session`: `state=3` playback plus the "Audio playback"
//!   section, which short-form players hit without publishing a session.
//! - `thermal_message/sconfig`: PowerKeeper's own scenario choice —
//!   21 video, 19 navigation, 9/10/13/16/20/23 game-family.
//! - Package tables as reinforcement only (user-approved combination):
//!   short-form apps and browsers.

use crate::engine::thermal_scenario as tsc;

mod probe;

pub use probe::{observe, read_floors};

/// Usage scenario label stored in Power buckets (stable, short strings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Sleep,
    Lock,
    Split,
    Float,
    Game,
    Video,
    ShortForm,
    Navigation,
    Browsing,
    Idle,
}

impl Scenario {
    pub fn as_label(self) -> &'static str {
        match self {
            Scenario::Sleep => "sleep",
            Scenario::Lock => "lock",
            Scenario::Split => "split",
            Scenario::Float => "float",
            Scenario::Game => "game",
            Scenario::Video => "video",
            Scenario::ShortForm => "short",
            Scenario::Navigation => "nav",
            Scenario::Browsing => "browse",
            Scenario::Idle => "idle",
        }
    }
}

/// CPU floors at observation time (kHz as they live in `msm_performance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Floors {
    pub little_khz: u32,
    pub big_khz: u32,
}

/// Floor regime at observation time. MIUI's screen-on floor is
/// interaction-scoped (device evidence 2026-11-26): the idle pin reads
/// 1248000/979200, a touch blips the big cluster to ~1094400 (<2.5 s), an
/// app-launch boost pins the launch target for ~10–50 s, and screen-off
/// releases everything to 0. The regime helps attribute `Locked` plan
/// statuses and boost windows; the observer never fights the floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorRegime {
    /// All `cpu_min_freq` entries are 0 (screen-off release or adb-driven).
    Floorless,
    /// Idle screen-on pin (or below): little <= 1.3 GHz, big <= 1.4 GHz.
    Pin,
    /// Above the pin range: MIUI wake/launch boost is in progress.
    Boost,
}

impl FloorRegime {
    pub fn as_label(self) -> &'static str {
        match self {
            FloorRegime::Floorless => "floorless",
            FloorRegime::Pin => "pin",
            FloorRegime::Boost => "boost",
        }
    }
}

/// Pin-range ceilings (surya measured values: 1248000 little / 979200 big
/// idle, 1324800 big during the game launch, 1094400 touch blip).
const PIN_LITTLE_MAX_KHZ: u32 = 1_300_000;
const PIN_BIG_MAX_KHZ: u32 = 1_400_000;

pub fn floor_regime(f: &Floors) -> FloorRegime {
    if f.little_khz == 0 && f.big_khz == 0 {
        FloorRegime::Floorless
    } else if f.little_khz <= PIN_LITTLE_MAX_KHZ && f.big_khz <= PIN_BIG_MAX_KHZ {
        FloorRegime::Pin
    } else {
        FloorRegime::Boost
    }
}

/// One probe observation. `None` fields mean the probe could not read that
/// source (the classifier must degrade gracefully, never fabricate).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observation {
    /// Foreground package owning a floating (`mode=pinned`) window.
    pub pinned: Option<String>,
    /// Package whose media session reports `state=3` (playing), if any.
    pub media_playing_pkg: Option<String>,
    /// Packages with active audio playback (most recent first).
    pub audio_playback: Vec<String>,
    /// Decoded base of the live `sconfig` (PowerKeeper's scenario choice).
    pub sconfig_base: Option<i32>,
    /// Live floor sample for the regime marker.
    pub floors: Option<Floors>,
}

/// Inputs the main loop resolves at classification time.
pub struct Scene<'a> {
    pub screen_on: bool,
    pub locked: bool,
    pub split: bool,
    pub fg: Option<&'a str>,
    /// The foreground app is mapped to the Game profile (user-owned rule).
    pub game_mapped: bool,
    pub obs: &'a Observation,
}

/// MIUI game-family `sconfig` bases: 9 game, 10 benchmark, 13 pubg,
/// 16 game2, 20 game-normal, 23 yuanshen.
const GAME_BASES: [i32; 6] = [9, 10, 13, 16, 20, 23];

/// Short-form players known to publish audio playback without a media
/// session. Reinforcement only: TikTok (`com.ss.android.ugc.trill`) is
/// device-verified 2026-11-26.
const SHORT_FORM_PKGS: &[&str] = &[
    "com.ss.android.ugc.trill",
    "com.zhiliaoapp.musically",
    "com.instagram.android",
];

/// Browsers. Reinforcement only (telemetry label, never a write path).
const BROWSER_PKGS: &[&str] = &[
    "com.android.chrome",
    "org.mozilla.firefox",
    "com.opera.browser",
    "com.opera.mini.native",
    "com.sec.android.app.sbrowser",
    "com.mi.globalbrowser",
    "com.brave.browser",
    "com.microsoft.emmx",
    "com.duckduckgo.mobile.android",
];

pub fn is_short_form(pkg: &str) -> bool {
    SHORT_FORM_PKGS.contains(&pkg)
}

pub fn is_browser(pkg: &str) -> bool {
    BROWSER_PKGS.contains(&pkg)
}

/// Pure classification. Sleep only for a screen-off panel; the priority is
/// lock > split > floating > game > MIUI scenario (nav/video) > attributed
/// playback > package table > idle.
pub fn classify(s: Scene) -> Scenario {
    if !s.screen_on {
        return Scenario::Sleep;
    }
    if s.locked {
        return Scenario::Lock;
    }
    if s.split {
        return Scenario::Split;
    }
    if s.obs.pinned.is_some() {
        return Scenario::Float;
    }
    if s.game_mapped {
        return Scenario::Game;
    }
    if let Some(base) = s.obs.sconfig_base {
        if GAME_BASES.contains(&base) {
            return Scenario::Game;
        }
        if base == 19 {
            return Scenario::Navigation;
        }
        if base == 21 {
            return Scenario::Video;
        }
    }
    let fg = s.fg.unwrap_or_default();
    if !fg.is_empty() {
        if s.obs.media_playing_pkg.as_deref() == Some(fg) {
            return Scenario::Video;
        }
        if s.obs.audio_playback.iter().any(|p| p == fg) && is_short_form(fg) {
            return Scenario::ShortForm;
        }
        if is_browser(fg) {
            return Scenario::Browsing;
        }
    }
    Scenario::Idle
}

#[cfg(test)]
mod tests;

/// Reads `thermal_message/sconfig` and returns PowerKeeper's decoded base.
/// `Some(0)` is a real "default scenario" answer (it falls through in
/// [`classify`]); `None` = unreadable or an unknown raw value.
pub fn read_sconfig_base() -> Option<i32> {
    let raw = crate::engine::probe::read("/sys/class/thermal/thermal_message/sconfig")?;
    let raw: i32 = raw.trim().parse().ok()?;
    let decoded = tsc::decode(raw);
    decoded.known.then_some(decoded.base)
}
