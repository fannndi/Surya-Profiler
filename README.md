# Surya Profiler

Performance profiler/tuner for the **POCO X3 NFC** (`surya` / `sm6150` /
`SDMMAGPIE`) on **MIUI 14 / Android 12** with root (APatch).

Derived from the architecture and safety rules of MiFineTune (the MIUI 12 /
Android 10 reference, not bundled in this repository), with every device
assumption re-audited on:

- ROM `V14.0.2.0.SJGIDXM` (MIUI 14, Android 12, SDK 31)
- kernel `4.14.190-perf-g75201eeb4293`
- APatch root

## Status

- Rust engine + daemon: **371 unit tests + 30 daemon E2E pass**, clippy/fmt clean.
- Android app: **66 JVM tests**, builds (`app-debug.apk`) and is device-tested.
- 0.15.0 stale-QoS release (**device-verified 2026-12-05**): with the opt-in
  `qos_release` switch on, the real daemon released an unchanged high
  `msm_performance.cpu_min_freq` to zero after 60 s idle, dropping
  `scaling_min_freq` to 576/652 kHz; the cycle repeated after MIUI re-applied
  the floor. Only `cpu_min_freq` is written; `sched_boost`, `cpu_max_freq`,
  `cpu_boost` and thermal are untouched. Default OFF; the audit device left
  it ON. 0.14.0 floors/caps/wake fixes remain in place. The audit device runs
  a custom 4.14.206 kernel; re-verify the 4.14.190 evidence on stock.
- 0.17.0 adaptive QoS release + PSI + per-UID insight + trace
  (**device-verified 2026-12-06**): with `qos_release_adaptive=true`, the
  daemon releases the MIUI floor to zero after 3 s of touchscreen quiet and
  PSI CPU `some avg10 < 5`, while a recent touch or a contended CPU keeps
  it. A 7-minute idle sample measured floor low **100 %** (policy0 88.1 % at
  576 MHz, policy6 98.8 % at 652 MHz); a 16-thread contention test kept the
  floor until PSI fell below 5, then released with `load1` still 2.23.
  `insight uid` (per-UID frequency mix) and `trace qos` (tracefs writer
  attribution: the root `perf@2.2-servic` HAL and the daemon) are read-only.
- 0.16.0 QoS-release reliability + telemetry (**device-verified 2026-12-06**):
  a perf-HAL re-apply after an accepted write no longer arms the five-minute
  backoff (only a real write error does), and the daemon logs a five-minute
  duty-cycle summary. A 7-min idle sample measured the floor low **87.6%** /
  high **12.4%** (one 60 s episode at 1248/979); the first summary logged
  52% low during the grace, the next 100% low. Residency delta: 74.4% at
  576 MHz and 13.8% at 1248 MHz (little), 84.9% at 652 MHz and 13.5% at
  979 MHz (big). Instantaneous `scaling_cur_freq` is sampling-biased; use
  `time_in_state`.
- Battery insight + battery care: **host-only** (device E2E pending; checklist
  in `docs/DEVICE-E2E.md`, matrix in `docs/BATTERY-INSIGHT.md`).
- Device E2E: **passed 2026-11-26** for v0.11.0 (Power usage: live
  797 mA/3.51 W at 85% vs kernel `-798645 µA`/`4403272 µV`, USB_CDP input
  via uevent, bypass warning, screen-off Sleep bucket, per-app/profile rows,
  Clear, history across Service OFF/ON, 19/19 stock restore; Phase 0:
  startup peek, legacy history healing, Power reconnect after SIGKILL,
  crash-hold recovery, camera yield and MIUI `sconfig=12` preserved through
  Service OFF), and 2026-11-24 for v0.10.0 (per-app 0.8 render scale with
  `mCompatFrame=864×1920`, display `hd` 720p/320 with exact density-400
  restore, combined 576×1280, force-stop exit restore), v0.9.0 (thread
  placement, thermal repair, UFS health) and the earlier suites. Evidence:
  [docs/HISTORY.md](docs/HISTORY.md).

## Features

| Surface | Behaviour |
|---|---|
| Device Profile | 3 cards: Power Save, Balance, Game. Tap = apply + become the universal base. |
| Sleep | Hidden screen-off profile after a 10 s grace period; `powersave` at the 576/652 kHz floor. |
| CPU floor | Every profile declares both per-policy floors. The engine stages its floor underneath MIUI's QoS, restores a cap clamped up to the boost, and reasserts a stale floor after the QoS releases. An opt-in experimental switch releases a stale `msm_performance.cpu_min_freq` hold to zero after 60 s idle; the adaptive sub-switch cuts that to 3 s of touch quiet + low PSI (only that node; off by default, skipped for Game/video/camera/phone/split). |
| Apps Profile | Map an app to Default / Power Save / Balance / Game while it is in front. |
| Dynamic Profile | ON = a mapped app overrides the base while it is in front; any unmapped app (including the launcher and Surya Profiler) returns to the base. OFF = base only. |
| Thread placement | Opt-in (default OFF): while a Game-mapped app is in front, pins the Unity/Unreal main+render threads to the gold cores; restores the captured affinity on leave, screen off, lock and Service OFF. |
| Render scale | Opt-in per app: Android 12 per-app buffer downscale (`cmd game downscale`). Aspect ratio and dp layout stay unchanged (only DPR/buffer shrinks); restores the captured prior override on unmap/Service OFF. Great for GPU-bound games; video decode may not drop. |
| Display scale | Optional system-wide exact 20:9 presets (`wm size` + density): 80/75/70/HD 720p standard/HD compact/60/50. Captures the user's exact size/density and restores it on Service OFF. Default OFF. |
| Multi-window | Split screen is forced to Balance (dumpsys window probe). |
| MIUI saver follow | A Power Save-mapped app turns MIUI Battery Saver on; leaving restores the user value. |
| Service | FGS + QS tile + boot receiver. ON starts the daemon; OFF restores stock. |
| Automation | `SET_PROFILE` only (Tasker/MacroDroid/adb). |
| R&D | One global `input_suspend` switch in Settings → Advanced; auto-released on Service OFF. |
| Custom thermal | Active Device Profile selects a custom encrypted `mi_thermald` config (balance/game/powersave/sleep). The map is generated from the vendor map plus private `sconfig` 60–63; stock MIUI is the fallback. |
| MIUI thermal awareness | Decodes PowerKeeper scenario IDs/offsets, shows MIUI performance mode, and yields to camera/phone/ARVR/performance while keeping custom thermal for video/game/benchmark. |
| Diagnostics | Read-only daemon/env/thermal/history/log, MIUI `sconfig`, scenario, profile/live/MIUI CPU floors, lowest OPP, caps, cooling states, takeover state, per-UID frequency residency (`insight uid`) and the newest `mi_thermald` throttle events. |
| Power usage | Read-only live charging/usage (mA, battery-side W, voltage, temperature, charger input when exposed), 3 s/30 s sampling, 1-minute history chart (1h/6h/24h), charge sessions, all-time peaks, per-profile and per-app averages. Daemon-owned JSONL history; no charge control. |
| Battery insight | On-demand read-only wake sources (kernel counters + mark baseline), top battery use (`dumpsys batterystats`, wake-lock fallback), CPU use now (2 s `/proc` sample), CPU frequency residency (`time_in_state`), battery health (`dumpsys battery`) and temperature/screen-off drain alerts. Nothing is written. |
| Battery care | Opt-in temperature warning and drain alert, captured animation-scale hold, selected-app hibernation after screen-off (`am kill`/`force-stop`, protected/foreground/charging skipped) and a screen-off Wi-Fi keeper that only restores a Wi-Fi the user had on. |
| Privacy system mod | Window-level `FLAG_SECURE` removal (screenshots/recording) and a per-app Developer options/USB-debugging spoof. On-device DEX patch into `/data`, hash-gated to the pinned MIUI build, applied by a bind-mount boot script; no module, no `/system` write. Soft apply/unapply via a zygote restart. See [docs/PRIVACY.md](docs/PRIVACY.md). |
| Background | Settings shows a live battery-optimization exemption check; `doctor` adds MIUI whitelist/appops/millet checks. |

Removed on purpose: per-app DND, refresh-rate follow, charge limit,
bypass-charging policy, battery/thermal guards, quiet hours, backup/import,
boost/jank overlay, storage maintenance, and the game-mode checker. The
project is intentionally small. The scheduler/WALT track is R&D only
([docs/EVIDENCE-DEVICE.md](docs/EVIDENCE-DEVICE.md)).

## Architecture

```
Compose UI ──► HomeViewModel ─────────────────┐
   │             │ (apply/restore while off)  │ CLI: surya-prof apply ...
   │             ▼                            ▼
   │      DynamicProfileService ──► DaemonClient ──► su ──► surya-prof serve
   │        (FGS + notification)      │  JSON-lines on stdio   (root daemon)
   │                                  │                          │
   └── DynamicProfileState ◄── events ┘                    ┌─────┴─────┐
       (StateFlows for the UI)                             │ arbiter   │
                                                           │ worker    │
   config.json (app-owned, atomic) ── read ──────────────► │ watchers  │
                                                           │ bridge    │
                                                           │ engine    │
                                                           └───────────┘
```

- The Rust daemon owns every decision and every write.
- The Kotlin app is a thin client: Compose UI, FGS lifecycle, `su` plumbing,
  Android-only signals (screen/keyguard).
- `config.json` is app-owned and written atomically; the daemon reads it at
  start, on `config_changed`, and on mtime changes.
- State lives in `/data/adb/suryaprofiler/` (including append-only
  `power-history.jsonl` + `power-peaks.json`); the binary is deployed to
  `/data/local/tmp/suryaprofiler/surya-prof`.

### Config schema 2

```json
{
  "schema": 2,
  "enabled": false,
  "dynamic": true,
  "custom_thermal": true,
  "base_profile": "balance",
  "app_map": {
    "com.android.chrome": "powersave"
  },
  "rnd_input_suspend": false,
  "thread_affinity": false,
  "app_downscale": { "com.netmarble.skiagb": "0.8" },
  "display_scale": "off"
}
```

`custom_thermal` defaults to `true` (automatic per Device Profile). Schema 3
adds opt-in battery care: `temp_warn`/`temp_warn_c`,
`drain_alert`/`drain_alert_rate`, `animation_scale`,
`hibernate_apps`/`hibernate_min`/`hibernate_mode`/`hibernate_pkgs`/
`protected_apps`, and `wifi_keep`. Schema 1 files are normalized on first app
load: `app_profiles[*].profile` is folded into `app_map`, and every removed
key is dropped.

## MIUI 14 constraints that shaped the design

1. **The screen-on CPU floor is MIUI's and interaction-scoped**:
   `msm_performance.cpu_min_freq` is typically `1612800` little / `1843200`
   big during a wake/touch boost, but that boost lasts only ~1–3 s and
   adb-driven sessions can run floor-less. Writing `scaling_min_freq` below
   the live value is clamped; a cap below it is planned `Locked` and retried
   once after the boost decays. The engine always reads the live floor.
2. **Foreground events are `wm_*`**, not `am_*`:
   `wm_resume_activity`, `wm_set_resumed_activity`. A cold/cleared event
   buffer falls back to `dumpsys activity activities`. Surya Profiler is a
   normal foreground app (never offered in Apps Profile): opening it from a
   mapped app returns to the universal base. Only real overlays (SystemUI,
   IME, permission dialogs) are transient.
3. **Split screen is not in `ProcessMonitor`** on this build; a
   `dumpsys window` probe reads `visible=true mode=split-screen-*` plus the
   task affinity (`A=<uid>:<pkg>`).
4. **MIUI Battery Saver** is `Settings.Global low_power`; the bridge holds the
   user's value and restores it on release.
5. **`input_suspend` is the only charge node the app may write**, and only
   through the R&D switch. `battery_charging_enabled` stays framework-owned.
6. **Thermal takeover is opt-in by profile**: the daemon installs four
   encrypted configs under `/data/vendor/thermal/config` with private
   `sconfig` indices **60–63** and follows the active Device Profile. The map
   is generated from `/vendor/etc/thermal-map.conf`, so stock entries stay
   across MIUI updates. `mi_thermald` rejects map IDs >64, so 60–63 is the
   highest safe private range. PowerKeeper IDs 20–25 (+30/+100/+200/+500 offsets)
   are decoded and never confused with ours. MIUI camera/phone/ARVR/performance
   scenarios are yielded to; video/game/benchmark keep the custom profile.
   Service OFF removes the custom files and restores the captured `sconfig`.
   The configs keep the stock battery charging ladder; the app never touches
   charge nodes.

Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), protocol: [docs/PROTOCOL.md](docs/PROTOCOL.md), thermal: [docs/THERMAL.md](docs/THERMAL.md).

Full evidence: [docs/EVIDENCE-DEVICE.md](docs/EVIDENCE-DEVICE.md),
[docs/EVIDENCE-THERMAL.md](docs/EVIDENCE-THERMAL.md),
[docs/ROM-HARMONY.md](docs/ROM-HARMONY.md), [docs/HISTORY.md](docs/HISTORY.md).
Battery insight/care reference matrix:
[docs/BATTERY-INSIGHT.md](docs/BATTERY-INSIGHT.md).

## Build

```bash
./scripts/check.sh     # fmt, clippy, Rust tests, Kotlin tests, APK
./scripts/build.sh     # cross-build arm64 + APK
./scripts/deploy.sh    # adb install + device health summary
```

Prerequisites: Rust stable, `cargo-ndk`, Android SDK + NDK
(`30.0.16248370` by default), JDK 17, and `adb` for deploy. `syncCore` copies
`core/profiles.json` and the release `surya-prof` binary into
`app/src/main/assets/`; `check-assets.sh` fails if the bundled binary/profile
pack is stale or the versions disagree.

Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · protocol:
[docs/PROTOCOL.md](docs/PROTOCOL.md) · thermal:
[docs/THERMAL.md](docs/THERMAL.md) · privacy:
[docs/PRIVACY.md](docs/PRIVACY.md) · device matrix:
[docs/DEVICE-E2E.md](docs/DEVICE-E2E.md).

## CLI

| Command | Purpose |
|---|---|
| `serve` | stdio daemon (JSON-lines; app-driven lifecycle) |
| `plan <id>` | dry-run: what would be written, per-key status |
| `apply <id>` | snapshot → write → read-back verify → set active (refused while the daemon runs) |
| `verify <id>` | drift detection (read-only) |
| `restore` | release holds + write the stock snapshot back (explicit repair / Service OFF) |
| `clean` | release saver/input-suspend/thermal holds without a daemon |
| `thermal-clean` | remove an orphaned custom thermal takeover (root) |
| `privacy status\|install\|remove\|apply\|unapply` | FLAG_SECURE system mod (root; no `/system` write) |
| `status` | active profile, snapshot, catalog, device info |
| `doctor` | environment self-check (incl. BatteryService/fuel-gauge consistency) |
| `insight <wakeups\|topdrain\|cpunow\|battery> [--mark]` | read-only battery/heat snapshot; `--mark` saves the wakeup baseline |
| `probe` | read every catalog node (JSON) |
| `profiles` / `catalog` | bundled profiles / full parameter catalog |

## Safety

- Every profile write goes through `catalog::guard_path` (catalog membership
  + forbidden-prefix check); thermal takeover has its own explicit allowlist.
  Framework paths (`msm_performance`, perf HAL, charge internals, SELinux)
  are never profile targets.
- Read-back verification is a hard gate for real drift. A stricter framework
  clamp (thermal cap / QoS floor) is recorded as framework-held, not silently
  rewritten; a lost cap/floor is a failure.
- `stock.json` is a persistent union-stock baseline; forced applies reconcile
  every union key.
- **Service OFF = true stock restore**: release holds (MIUI saver + R&D input
  suspend), remove the custom thermal map/configs, restore `sconfig`, write
  `stock.json` back, verify, then stop. A failed/unconfirmed restore keeps the
  service ON. No reboot is needed.
- The daemon also restores stock on a clean exit when a profile is still
  active (app/service killed).
- No SELinux changes, no `persist.sys.aries.*` props, no vendor dfps props.

## Attribution

Architecture and several implementation patterns are derived from
MiFineTune (reference architecture; local only, not bundled) (Apache-2.0). See `NOTICE`.
