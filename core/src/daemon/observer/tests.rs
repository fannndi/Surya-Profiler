//! Scenario observer unit tests (classification + probe parsers).

use super::probe::{parse_cpu_min_freq, parse_media_session};
use super::*;
use crate::daemon::watcher::parse_pinned;

fn obs() -> Observation {
    Observation::default()
}

fn scene(fg: Option<&str>, o: &Observation) -> Scenario {
    classify(Scene {
        screen_on: true,
        locked: false,
        split: false,
        fg,
        game_mapped: false,
        obs: o,
    })
}

#[test]
fn screen_off_is_sleep_and_lock_wins_over_everything() {
    let mut o = obs();
    o.pinned = Some("com.google.android.youtube".into());
    assert_eq!(
        classify(Scene {
            screen_on: false,
            locked: true,
            split: true,
            fg: Some("com.google.android.youtube"),
            game_mapped: true,
            obs: &o,
        }),
        Scenario::Sleep
    );
    assert_eq!(
        classify(Scene {
            screen_on: true,
            locked: true,
            split: false,
            fg: Some("com.google.android.youtube"),
            game_mapped: true,
            obs: &o,
        }),
        Scenario::Lock
    );
}

#[test]
fn split_and_floating_win_over_game_mapping() {
    let mut o = obs();
    o.sconfig_base = Some(9);
    // Split beats game; floating beats game too (user can float over split
    // or launch a game while a float is up — priority is visual layout).
    assert_eq!(
        classify(Scene {
            screen_on: true,
            locked: false,
            split: true,
            fg: Some("com.netmarble.skiagb"),
            game_mapped: true,
            obs: &o,
        }),
        Scenario::Split
    );
    o.pinned = Some("com.google.android.youtube".into());
    assert_eq!(scene(Some("com.netmarble.skiagb"), &o), Scenario::Float);
}

#[test]
fn game_mapping_and_miui_game_sconfigs_map_to_game() {
    let o = obs();
    assert_eq!(scene(Some("com.netmarble.skiagb"), &o), Scenario::Idle);
    assert_eq!(
        classify(Scene {
            screen_on: true,
            locked: false,
            split: false,
            fg: Some("com.netmarble.skiagb"),
            game_mapped: true,
            obs: &o,
        }),
        Scenario::Game
    );
    for base in [9, 10, 13, 16, 20, 23] {
        let mut o = obs();
        o.sconfig_base = Some(base);
        assert_eq!(scene(Some("com.android.chrome"), &o), Scenario::Game);
    }
}

#[test]
fn miui_video_and_navigation_sconfigs_are_recognized() {
    let mut o = obs();
    o.sconfig_base = Some(21);
    assert_eq!(
        scene(Some("com.google.android.youtube"), &o),
        Scenario::Video
    );
    // MIUI's video label wins even without a media session (YouTube Shorts).
    assert_eq!(scene(Some("com.miui.home"), &o), Scenario::Video);
    let mut o = obs();
    o.sconfig_base = Some(19);
    assert_eq!(
        scene(Some("com.google.android.apps.maps"), &o),
        Scenario::Navigation
    );
    // A raw offset value decodes to its base upstream; an unknown base never
    // invents a scenario.
    let mut o = obs();
    o.sconfig_base = Some(7);
    assert_eq!(scene(Some("com.android.chrome"), &o), Scenario::Browsing);
}

#[test]
fn attributed_media_playback_is_video_only_for_its_owner() {
    let mut o = obs();
    o.media_playing_pkg = Some("com.google.android.youtube".into());
    assert_eq!(
        scene(Some("com.google.android.youtube"), &o),
        Scenario::Video
    );
    // A playing session owned by a background app does not label the
    // foreground browser as video.
    assert_eq!(scene(Some("com.android.chrome"), &o), Scenario::Browsing);
}

#[test]
fn short_form_needs_playback_without_a_session() {
    let mut o = obs();
    o.audio_playback = vec!["com.ss.android.ugc.trill".into()];
    assert_eq!(
        scene(Some("com.ss.android.ugc.trill"), &o),
        Scenario::ShortForm
    );
    // Same signal on a non-short-form package falls through to the package
    // table / idle (conservative: MIUI's sconfig already labels video).
    assert_eq!(
        scene(Some("com.google.android.youtube"), &o),
        Scenario::Idle
    );
}

#[test]
fn browsers_label_browsing_and_everything_else_is_idle() {
    assert_eq!(
        scene(Some("com.android.chrome"), &obs()),
        Scenario::Browsing
    );
    assert_eq!(
        scene(Some("org.mozilla.firefox"), &obs()),
        Scenario::Browsing
    );
    assert_eq!(scene(Some("com.miui.home"), &obs()), Scenario::Idle);
    assert_eq!(scene(None, &obs()), Scenario::Idle);
}

#[test]
fn scenario_labels_are_stable() {
    // Labels are stored in power-history.jsonl; they must never change.
    assert_eq!(Scenario::Sleep.as_label(), "sleep");
    assert_eq!(Scenario::Lock.as_label(), "lock");
    assert_eq!(Scenario::Split.as_label(), "split");
    assert_eq!(Scenario::Float.as_label(), "float");
    assert_eq!(Scenario::Game.as_label(), "game");
    assert_eq!(Scenario::Video.as_label(), "video");
    assert_eq!(Scenario::ShortForm.as_label(), "short");
    assert_eq!(Scenario::Navigation.as_label(), "nav");
    assert_eq!(Scenario::Browsing.as_label(), "browse");
    assert_eq!(Scenario::Idle.as_label(), "idle");
}

#[test]
fn floor_regime_reads_the_measured_device_pattern() {
    // 2026-11-26 device capture: idle pin, touch blip, launch boost, off.
    let pin = Floors {
        little_khz: 1_248_000,
        big_khz: 1_248_000,
    };
    assert_eq!(floor_regime(&pin), FloorRegime::Pin);
    let blip = Floors {
        little_khz: 1_248_000,
        big_khz: 1_094_400,
    };
    assert_eq!(floor_regime(&blip), FloorRegime::Pin);
    let game_launch = Floors {
        little_khz: 1_248_000,
        big_khz: 1_324_800,
    };
    assert_eq!(floor_regime(&game_launch), FloorRegime::Pin);
    let launch = Floors {
        little_khz: 1_804_800,
        big_khz: 2_304_000,
    };
    assert_eq!(floor_regime(&launch), FloorRegime::Boost);
    let off = Floors {
        little_khz: 0,
        big_khz: 0,
    };
    assert_eq!(floor_regime(&off), FloorRegime::Floorless);
}

#[test]
fn parse_media_session_extracts_playing_owner_and_audio_uids() {
    // Fixture from the 2026-11-26 device capture (trimmed).
    let text = r#"Global priority session is com.android.server.telecom/HeadsetMediaButton (userId=0)
  HeadsetMediaButton com.android.server.telecom/HeadsetMediaButton (userId=0)
    ownerPid=1867, ownerUid=1000, userId=0
  Media button session is com.google.android.youtube/YouTube playerlib (userId=0)
    YouTube playerlib com.google.android.youtube/YouTube playerlib (userId=0)
      ownerPid=28103, ownerUid=10153, userId=0
      state=PlaybackState {state=3, position=36885, buffered position=0, speed=1.0, updated=40272146, actions=8615, custom actions=[], active item id=-1, error=null}
Audio playback (lastly played comes first)
  uid=10163 packages=com.ss.android.ugc.trill
  uid=10153 packages=com.google.android.youtube
Media session config:
"#;
    let m = parse_media_session(text);
    assert_eq!(m.playing_pkg.as_deref(), Some("com.google.android.youtube"));
    assert_eq!(
        m.audio,
        vec!["com.ss.android.ugc.trill", "com.google.android.youtube"]
    );
}

#[test]
fn parse_media_session_paused_is_not_playing() {
    let text = "  Media button session is com.google.android.youtube/YouTube playerlib (userId=0)\n      state=PlaybackState {state=1, position=0, buffered position=0, speed=1.0, updated=40203305, actions=8192, custom actions=[], active item id=-1, error=null}\n";
    let m = parse_media_session(text);
    assert_eq!(m.playing_pkg, None);
    assert!(m.audio.is_empty());
}

#[test]
fn parse_cpu_min_freq_covers_pin_boost_and_release() {
    let pin = "0:1248000 1:1248000 2:1248000 3:1248000 4:1248000 5:1248000 6:979200 7:979200 ";
    assert_eq!(
        parse_cpu_min_freq(pin),
        Some(Floors {
            little_khz: 1_248_000,
            big_khz: 1_248_000
        })
    );
    let boost = "0:1804800 1:1804800 2:1804800 3:1804800 4:1804800 5:1804800 6:2304000 7:2304000 ";
    assert_eq!(
        parse_cpu_min_freq(boost),
        Some(Floors {
            little_khz: 1_804_800,
            big_khz: 2_304_000
        })
    );
    let off = "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0 ";
    assert_eq!(
        parse_cpu_min_freq(off),
        Some(Floors {
            little_khz: 0,
            big_khz: 0
        })
    );
    assert_eq!(parse_cpu_min_freq("garbage"), None);
    assert_eq!(parse_cpu_min_freq(""), None);
}

#[test]
fn parse_pinned_finds_the_floating_window() {
    // 2026-11-26 fixture: YouTube Shorts floating over TikTok's foreground.
    let text = r#"      mPreferredTopFocusableRootTask=Task{a23ecfd #116 type=standard A=10163:com.ss.android.ugc.trill U=0 visible=true mode=fullscreen translucent=false sz=1}
      * Task{2cee764 #135 type=standard A=10153:com.google.android.youtube U=0 visible=true mode=pinned translucent=false sz=1}
      * Task{a23ecfd #116 type=standard A=10163:com.ss.android.ugc.trill U=0 visible=true mode=fullscreen translucent=false sz=1}
"#;
    assert_eq!(
        parse_pinned(text).as_deref(),
        Some("com.google.android.youtube")
    );
    assert_eq!(parse_pinned("no pinned window here"), None);
}
