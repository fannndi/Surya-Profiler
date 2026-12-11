# AGENTS.md — Surya Profiler

Device: **POCO X3 NFC, surya / sm6150 / SDMMAGPIE, MIUI 14 V14.0.2.0.SJGIDXM,
Android 12 / SDK 31, kernel 4.14.190, root APatch**.

Read the R&D evidence before changing the engine/catalog (consolidated
2026-11-24 — the old `research/` tree now lives under `docs/`):

- `docs/EVIDENCE-DEVICE.md` — device facts, MIUI deltas, runtime behavior,
  scheduler R&D, log signals, the full 95-entry catalog probe (92 catalog
  entries in the current build)
- `docs/EVIDENCE-THERMAL.md` — thermal evidence, catalog status, profile
  design, the reference value matrix and the perf-HAL resource overlap
- `docs/ROM-HARMONY.md` — who owns every node (writer chains, shared
  surface, boost hint inventory)
- `docs/HISTORY.md` — dated device-E2E and RE-session evidence (full text)
- `docs/OPEN-QUESTIONS.md` — the live backlog

## Doc map

| File | What it is |
|---|---|
| `README.md` | project landing (GitHub) |
| `AGENTS.md` | this file — the agent/LLM entry point |
| `CHANGELOG.md` | version history |
| `docs/ARCHITECTURE.md` | layering rules and data flow |
| `docs/PROTOCOL.md` | daemon ↔ app JSON-lines protocol |
| `docs/THERMAL.md` | thermal takeover design + REA-confirmed internals |
| `docs/ROM-HARMONY.md` | node ownership map (shared/forbidden) |
| `docs/DEVICE-E2E.md` | the device E2E checklist to run per release |
| `docs/PRIVACY.md` | FLAG_SECURE system mod + per-app developer-options spoof |
| `docs/BATTERY-INSIGHT.md` | HyperCool clean-room adaptation matrix + battery insight/care design |
| `docs/EVIDENCE-*.md`, `docs/HISTORY.md`, `docs/OPEN-QUESTIONS.md` | R&D evidence (read-only; do not edit without adding a dated section) |
| `tools/` | one-off R&D scripts + `perf-hal-runtime-writers.txt` |

## Architecture in one paragraph

The Rust daemon (`core/src/daemon/`, started as `surya-prof serve`) owns every
decision and every write. The Kotlin app is a thin client: Compose UI,
foreground service + notification, `su` process plumbing, and Android-only
signals (screen/keyguard). They talk JSON-lines over stdio; `config.json`
(app-owned, in `filesDir`) is the only shared file for user intent. The engine
(`core/src/engine/`) is the only code that writes parameters, always through
the catalog guard.

## Hard rules

1. **MIUI 14 floor** — never write `msm_performance.cpu_max_freq`,
   `sched_boost`, or any `cpu_boost` parameter other than `input_boost_freq`.
   The only `msm_performance` write allowed is the **opt-in** `qos_release`
   path (`core/src/daemon/qos_release.rs`): `cpu_min_freq` only, to zero,
   after either the floor has been high and unchanged for 60 s (safe mode)
   or the touchscreen has been quiet for 3 s with PSI CPU `some avg10 < 5`
   (opt-in adaptive mode), while the screen is on and the device is
   idle/browsing/locked, with no Game/video/camera/phone/split scenario and
   low load. Adaptive mode reads only the `NVT-ts` IRQ sum from
   `/proc/interrupts` and `/proc/pressure/cpu`; it never opens or grabs
   `/dev/input`. With both signals live it skips the lagging 1-minute
   `load1` guard; the safe mode and the adaptive fallback keep
   `load1 < 1.5`. It never touches `cpu_max_freq`,
   `sched_boost`, `cpu_boost` or thermal; the normal catalog guard still
   rejects `msm_performance` for every profile. The kernel source shows the
   node is a soft notifier (`perf_adjust_notify()` ->
   `cpufreq_verify_within_limits()`), and the driver rejects a trailing space
   (`EINVAL`). The floor is written by the root QTI perf HAL
   (`vendor.qti.hardware.perf@2.2-service`) through the same sysfs node; the
   daemon cannot block that writer (`0644 root:root`) and can only re-release
   after the stale grace. A write accepted by the driver must not arm the
   five-minute backoff just because the HAL re-applied the floor before the
   read-back; only a failed write backs off. The live screen-on CPU floor
   (typically 1612800 little /
   1843200 big) otherwise belongs to MIUI's power policy. It is
   **interaction-scoped**, not a constant screen state: a wake boost lasts
   ~3–10 s and an app-launch boost ~40 s (measured 2026-11-24;
   MIUI *restores the previous floor* on release), while adb-driven sessions
   can run floor-less. Always use the live `scaling_min_freq`, never a
   hardcoded floor. Every profile declares both per-policy floors (576000
   little / 652800 big on this build); the kernel advertises a 300000 OPP
   but has never selected it, so it is not written. A profile floor below the
   active QoS is staged **once** underneath it (the kernel restores the
   requested policy min when the boost releases); a routine plan must not
   rewrite it every tick.
2. **Max ≥ floor** — a `scaling_max_freq` below the live `scaling_min_freq`
   is silently clamped by the kernel. The engine plans it as `Locked` and
   retries once after a transient boost decays; do not write a value that can
   never read back during a persistent floor. `state.json` also tracks every
   verified engine write (`written`): a cap/floor the engine itself set is
   raised/lowered on a profile switch, while a stricter live thermal/QoS cap
   still wins. Never remove that distinction: without it, Power Save → Game
   and sleep → wake silently keep the old cap. A cap that rose **above** the
   last verified write is an MIUI floor clamp, not a thermal cap: restore it
   to the profile value. A pack that writes `policyN.scaling_max_freq`
   without `policyN.scaling_min_freq` must be rejected by the parser.
3. **Single writer** — all writes go through the daemon (or the CLI while the
   service is off). The app never writes sysfs/proc directly.
4. **Harmony guard** — only Free/Baseline catalog nodes; `guard_path` rejects
   any path that is not a catalog entry (plus the documented `ALLOWED_EXACT`
   audit list) and framework-owned prefixes on every profile write. Thermal
   takeover uses its own explicit allowlist. Never touch SELinux,
   `persist.sys.aries.*`, or vendor dfps props.
5. **Watchers** — foreground tags are `wm_resume_activity` /
   `wm_set_resumed_activity`. A cold/cleared event buffer falls back to
   `dumpsys activity activities`; the first decision of a run applies the base
   even when the foreground is transient. Surya Profiler itself is **not**
   transient: it is a normal unmapped foreground app, so leaving a mapped app
   for the profiler/launcher returns to the universal base. Only SystemUI,
   IMEs and permission dialogs are overlays. A real `last_fg` always wins over
   `last_real` for config/unlock decisions. `user_present` implies the panel
   is on; set `screen_on` there so a dropped `ACTION_SCREEN_ON` cannot pin the
   sleep profile for the rest of the session. Both `screen on` and
   `user_present` must re-evaluate immediately; waiting for the foreground
   watcher leaves the sleep profile in place for up to 12 s when the
   foreground package did not change (e.g. our own UI on the lock screen).
6. **Multi-window** — `ProcessMonitor` is silent for a real split on this
   build. Use the `dumpsys window` probe (`visible=true
   mode=split-screen-primary|secondary` + `A=<uid>:<pkg>`), on foreground
   changes and every 5 supervisor ticks (15 s). Three consecutive probe
   failures clear a stale `multi_window` (and screen-off clears it) instead
   of forcing Balance forever; a spawn failure must clear the in-flight flag.
7. **MIUI saver follow** — only for a Power Save-mapped app in front, visible
   and unlocked, and never in split screen. Capture the user's `low_power`
   value and restore it on release.
8. **R&D input suspend** — the only charge node the app may write is
   `input_suspend`, through the single global Settings switch. Capture/restore
   the node; never touch `battery_charging_enabled`.
9. **Service OFF = true stock restore** — release holds, write `stock.json`
   back, verify, then stop. A failed/unconfirmed restore keeps the service ON.
   No reboot. The daemon also does this on a clean exit while a profile is
   active. A successful restore can be re-enabled by a fresh `enabled=true`
   (`restored_complete`), and a corrupt `state.json` must fail closed by
   scheduling the stock restore.
10. **Kernel invariants** — keep `ordered_pairs_with` (migrate pairs) and the
   pass-2 re-plan; `core_ctl` big cluster is disabled on this device.
11. **Asset sync** — `assembleDebug` runs `syncCore`; keep
   `core/profiles.json` and the release binary in `app/src/main/assets/` in
   lockstep.
12. **Device testing is mandatory** for engine/daemon changes.
13. **Thermal takeover is profile-scoped and reversible** — the daemon may
    install its four encrypted configs under `/data/vendor/thermal/config`
    with private `sconfig` **60–63**, and select them in lockstep with the
    active Device Profile. The custom map is generated from
    `/vendor/etc/thermal-map.conf` (stock entries preserved, 4K/8K fallbacks
    added when absent). `mi_thermald` rejects map IDs >64; do not move the
    private range above 64. Never modify `/vendor`, never fight MIUI camera
    (12/17/18), phone (8), ARVR (15) or performance mode (1 /
    `thermal-global-mode` / `persist.sys.thermal.config`); video/game/
    benchmark keep the active custom profile. Keep the stock `MONITOR-BAT`
    charging ladder, and remove the marker-owned files + restore `sconfig` on
    Service OFF. Ownership is evidence-based, never filename-only: a
    canonical `thermal-map.conf` is ours only when it contains our private
    entries (or our marker is present), so a foreign override is visible to
    `doctor --fix-thermal` and release can still finish. `temp_state` is an
    output, never a selector. Screen-on floors (big 1.8432 GHz, little
    1.6128 GHz) clamp lower thermal targets; use floor-aware steps.
14. **Thread placement is process-level, opt-in, and never widens** — the
    only non-sysfs write is `taskset` through `bridge/affinity/` (default
    off). Target only a Game-mapped app's own main process (uid ≥ 10000),
    only `UnityMain`/`GameThread` → cpu6–7 and `UnityGfx*`/`RenderThread`/
    `RHIThread` → cpu6, only when the mask is a subset of the live
    `Cpus_allowed_list`. Capture the per-tid mask in `affinity.json`, restore
    on leave/screen-off/lock/Service OFF/exit, and yield sticky when the app
    re-pins a thread. Restore only when the live mask is still ours, verify
    the process `starttime` against pid reuse, and retry against the live
    `Cpus_allowed_list`; a no-op fallback must never report `affinity_ok`.
    Never touch system processes or widen a mask.
15. **Render scale and display scale are captured holds** — per-app render
    scale uses the Android 12 `cmd game downscale` shell interface and must
    capture/restore the prior PlatformCompat override; never apply on a
    failed capture. Global display scale uses only exact 20:9 presets and
    captures the user's exact `wm size`/`wm density` overrides (default
    density 400 here), restoring them on Service OFF/exit; never `reset`
    blindly. Both are opt-in/default off, fail-closed in the release report,
    and have crash-recovery JSON files.
16. **Power usage telemetry is read-only and daemon-owned** — the fast sampler
    only reads `power_supply` nodes (sign: negative = charging, positive =
    discharging) and writes append-only one-minute buckets under
    `<state_dir>/power-history.jsonl`. It never writes charge/sysfs nodes;
    the R&D `input_suspend` switch remains the only charge write (rule 8).
    Per-app attribution is screen-on + unlocked only. Do not turn this into a
    charge limit/guard feature.
17. **Insight is read-only and on demand** — wakeup counters, `dumpsys
    batterystats`, `/proc` CPU use and `dumpsys battery` are parsed in
    `engine/insight/` and run from `daemon/insight.rs` on a short-lived thread.
    Never sample them on a timer, never block the 3 s decision loop, and never
    write a node. The wakeup "mark" baseline is the only file this writes.
18. **Battery care holds are opt-in and captured** — the animation scale is a
    `Settings.Global` hold (`animation.json`); hibernation only closes selected
    app processes (`am kill`/`force-stop`), skips foreground/protected/charging
    periods; Wi-Fi keep captures the state at screen-off and only re-enables a
    Wi-Fi that was on then (a Wi-Fi already off at screen-off stays off). None
    of these touch charge or thermal nodes. Screen-off/hibernation periods use
    wall/boot time: `Instant` stops during suspend and would stretch a 10 s
    grace or a 5 min hibernate across the night.
19. **Privacy system mod is separate from the profile lifecycle** — the
    FLAG_SECURE patch is installed by the CLI (`surya-prof privacy`) from the
    device's own framework jars into `/data`, hash-gated to the pinned build,
    and applied by a bind-mount boot script (`/data/adb/post-mount.d` and the
    `post-fs-data.d` fallback). It never writes `/system`, never installs a
    Magisk/APatch module, and is not released by Service OFF (that needs
    `privacy unapply`/reboot). The manual `privacy apply` must re-check the
    pinned build, live stock hash, patched hash and `chcon` before touching
    zygote; the UI must refuse Apply/Reboot on an unsupported build. The
    developer-options spoof is a daemon bridge hold for selected packages
    only; `adb_enabled=0` drops adb by design. A failed `settings get` is not
    an absent key and must never be restored as a fabricated `0`.

## File map (keep current)

### Rust (`core/`)

| Path | Responsibility |
|---|---|
| `src/lib.rs` | module index + `DEFAULT_PROFILES_JSON` |
| `src/logging.rs` | levelled logger: ring buffer + rotating file + stderr mirror |
| `src/main.rs` | binary entry (delegates to `cli.rs`) |
| `src/cli.rs` + `src/cli/commands.rs` | CLI: probe/profiles/plan/apply/restore/clean/verify/status/serve/doctor/thermal-clean/catalog/insight |
| `profiles.json` | 3 user profiles + hidden sleep |
| `src/engine/catalog/mod.rs` | tiers, kinds, lookup, `guard_path` |
| `src/engine/catalog/entries/` | parameter registry split by cpu/gpu-io/kernel/misc |
| `src/engine/catalog/forbidden.rs` | framework-owned paths / ALLOWED_EXACT |
| `src/engine/probe.rs` | read-only capture + option lists |
| `src/engine/env/` | telemetry model/parsers/sampler/scenario/sysfs + read-only `power.rs` probe |
| `src/engine/thermal_scenario/` | PowerKeeper `sconfig` ID/offset decoder + SP-game list |
| `src/engine/thermal_log.rs` | `mi_thermald` dump parser |
| `src/engine/crypt.rs` | AES-128-CBC encrypt/decrypt for thermal configs |
| `src/platform.rs` | process runner with timeout/backpressure |
| `src/engine/plan.rs` + `plan/` | plan, statuses, kernel-invariant pair checks, write order (`plan/freq.rs` owns the staged floor / floor-clamped cap ownership rules) |
| `src/engine/validate.rs` | per-kind validation; MIUI 14 max-vs-floor lock |
| `src/engine/readback.rs` | read-back rules + snapshot normalization |
| `src/engine/apply/` | apply/restore/verify + atomic store |
| `src/daemon/` | arbiter, worker, watchers, bridge, settings, env, stats, power |
| `src/daemon/power/` | fast power sampler, 1-min buckets, peaks, append-only JSONL history, efficiency digest (`report.rs`) |
| `src/engine/insight/` | read-only wakeup / batterystats / `/proc` CPU / `time_in_state` residency / per-UID `uid_time_in_state` / battery-health parsers |
| `src/daemon/insight.rs` | on-demand insight jobs + wakeup mark baseline |
| `src/daemon/alerts.rs` | temperature / screen-off drain threshold state |
| `src/daemon/hibernate.rs` | opt-in background-app hibernation |
| `src/daemon/bridge/wifi.rs` | opt-in screen-off Wi-Fi keeper |
| `src/daemon/bridge/animation.rs` | captured animation-scale hold |
| `src/daemon/observer/` | read-only scenario observer (classify, media/window/floor probes, tests) |
| `src/daemon/publisher.rs` / `instance.rs` | stdout JSON-lines writer / PID single-writer guard |
| `src/daemon/freq_audit.rs` | freq floor audit sentinel (external floor drift detection; screen-on repair only after the MIUI QoS is released) |
| `src/daemon/input.rs` | read-only `NVT-ts` touchscreen IRQ counter (adaptive QoS quiet window) |
| `src/daemon/qos_release.rs` + `qos_release/` | opt-in stale `msm_performance.cpu_min_freq` release (safe 60 s or adaptive 3 s quiet + PSI; only `cpu_min_freq=0`; five-minute duty-cycle summary) |
| `src/daemon/stune_boost.rs` + `stune_boost/` | opt-in interaction-scoped `schedtune.boost` (250 ms touch worker, 3 s quiet release, MIUI stand-down) |
| `src/daemon/thermal_control.rs` + `thermal_control/` | thermal anticipation for Game (pre-trip big-cap modulation, fail-closed to the profile cap) |
| `src/engine/trace/qos.rs` | on-demand tracefs `cpu_frequency_limits` capture + floor-writer attribution |
| `src/privacy/` | FLAG_SECURE DEX patcher, jar repack, boot script, privacy status |
| `src/daemon/bridge/` | saver, R&D input-suspend, thermal takeover + holds |
| `src/daemon/bridge/holds/dev_options.rs` | per-app developer-options/adb hold state |
| `src/daemon/commands.rs` | command dispatch + foreground/peek plumbing |
| `src/daemon/evaluate.rs` | decision point + 3 s supervisor |
| `src/daemon/worker.rs` | coalescing apply worker |
| `src/daemon/bridge/thermal/` | profile/paths/io/perf/map/install/select/sync/release/files |
| `src/daemon/bridge/affinity/` | opt-in Game thread placement (rules, `/proc`, `taskset`, restore) |
| `src/daemon/bridge/downscale/` | per-app render scale (`cmd game downscale`, prior capture/restore) |
| `src/daemon/bridge/display/` | global 20:9 display presets (`wm size`/density capture/restore) |
| `src/diagnose/` | `doctor` self-check (battery/miui/env/thermal/thermal-files) + `debug env` |
| `assets/thermal/` | plaintext balance/game/powersave/sleep configs (encrypted at runtime) |
| `tests/` | host E2E: protocol, foreground watcher, multi-window probe |

### Kotlin (`app/`)

| Path | Responsibility |
|---|---|
| `MainActivity.kt` | single ComponentActivity Compose host |
| `core/RootBridge.kt` | `su` exec + asset deploy |
| `core/FtClient.kt` / `Tuner.kt` | CLI client for service-off/restore paths |
| `core/PrivacyClient.kt` | privacy status/install/remove/apply client + reboot |
| `protocol/` | ProfileId, commands, typed events, diagnostics + power parsers |
| `config/` | AppConfig + pure ConfigCodec |
| `dynamic/DynamicProfileService.kt` | FGS lifecycle + Android signals + restore-on-stop |
| `dynamic/DaemonClient.kt` | daemon spawn, JSON-lines, stderr relay |
| `dynamic/DynamicProfileConfig.kt` | atomic schema-3 `config.json` writer |
| `dynamic/DynamicProfileState.kt` | StateFlows mirrored from events |
| `dynamic/DaemonNotifications.kt` | channel + notification builder |
| `dynamic/AutomationReceiver.kt` | `SET_PROFILE` only |
| `ui/` | Home, Apps, Power, Settings, Diagnostics, cards/dialogs, theme |
| `ui/PrivacyCard.kt` / `PrivacyAppsDialog.kt` / `PrivacyActions.kt` | system-mod card, app picker, privacy actions |

## Build

```bash
./scripts/check.sh     # fmt, clippy, Rust tests, Kotlin tests, APK
./scripts/build.sh     # cross-build arm64 + APK
./scripts/deploy.sh    # adb install + device health summary
```

Architecture: `docs/ARCHITECTURE.md`; protocol: `docs/PROTOCOL.md`; thermal:
`docs/THERMAL.md`; device matrix: `docs/DEVICE-E2E.md`.

## Testing conventions (LLM: follow these exactly)

- **Production files contain zero test code.** Every module's unit tests
  live in a sibling `<name>/tests.rs` (`daemon/proto.rs` + `proto/tests.rs`)
  or, for directory modules, in the module dir (`env/tests.rs`). The
  arch-checker only exempts `*/tests.rs` from the 300-line cap — keep it
  that way instead of moving logic into test files.
- `testutil.rs` / `test_util.rs` are `cfg(test)`-gated fixtures INSIDE the
  crate (unit tests need crate-private access; they cannot move to
  `core/tests/`). They build the one fake surya device.
- Host E2E lives in `core/tests/` (`daemon_smoke.rs`, `daemon_watchers.rs`,
  `common/`, `fixtures/`) and runs without a device using the env vars in
  the table below.
- Kotlin tests are JVM-only in `app/src/test/`; no tests inside
  `app/src/main`.
- Run everything with `./scripts/check.sh`; it also enforces asset
  lockstep and the architecture rules.

### Adding a catalog node (checklist)

1. Confirm nobody else writes it: check `docs/ROM-HARMONY.md` (writer
   chains + shared list) and `docs/EVIDENCE-THERMAL.md` (perf-HAL
   overlap). Framework-shared nodes stay shared (Baseline + reconcile),
   never forbidden.
2. Live-verify on device: existence, permissions, owner, fresh mtimes
   (`adb shell su -c ...`), and add the evidence to `docs/HISTORY.md`
   (dated section).
3. Add the entry to `core/src/engine/catalog/entries/` (correct file by
   kind) — `guard_path` rejects anything not cataloged, so this IS the
   allowlist.
4. Add kind-specific validation/plan/readback handling only if the value
   shape is new.
5. `cargo test --lib`, then device E2E (`docs/DEVICE-E2E.md`).

### Device E2E quickstart

`./scripts/build.sh && ./scripts/deploy.sh`, then follow
`docs/DEVICE-E2E.md`. Mandatory for engine/daemon changes (hard rule 12).

## Host simulation env vars

| Env var | Replaces |
|---|---|
| `SURYAPROFILER_LOGCAT_BIN` | `/system/bin/logcat` |
| `SURYAPROFILER_DUMPSYS_BIN` | `/system/bin/dumpsys` (peek + split probe) |
| `SURYAPROFILER_SETTINGS_BIN` | `/system/bin/settings` (saver flag) |
| `SURYAPROFILER_SYSFS_ROOT` | `/` (fake tree) |
| `SURYAPROFILER_LOG` | daemon log level (default `info`; config `log_level` overrides live) |
| `SURYAPROFILER_ENV_SAMPLE_MS` | 30 s sample cadence |
| `SURYAPROFILER_WATCHDOG_SECS` | 1800 s reconcile cadence |
| `SURYAPROFILER_SETTLE_MS` | 400 ms worker coalescing window |
| `SURYAPROFILER_SLEEP_DELAY_MS` | 10 s screen-off grace |
| `SURYAPROFILER_DEBOUNCE_MS` | 300 ms foreground debounce |
| `SURYAPROFILER_FLOOR_RETRY_MS` | 3500 ms one-shot retry after a transient MIUI boost (`0` disables) |
| `SURYAPROFILER_AUDIT_INTERVAL_MS` | 15000 ms freq floor audit sampling cadence |
| `SURYAPROFILER_AUDIT_GRACE_MS` | 30000 ms how long a high floor persists before the audit acts |
| `SURYAPROFILER_QOS_RELEASE_INTERVAL_MS` | 15000 ms opt-in stale QoS sampling cadence |
| `SURYAPROFILER_QOS_RELEASE_ADAPTIVE_INTERVAL_MS` | 3000 ms adaptive QoS sampling cadence |
| `SURYAPROFILER_QOS_RELEASE_GRACE_MS` | 60000 ms how long `msm_performance.cpu_min_freq` must stay high/unchanged before release |
| `SURYAPROFILER_QOS_RELEASE_QUIET_MS` | 3000 ms touchscreen quiet window for the adaptive release |
| `SURYAPROFILER_QOS_RELEASE_LAUNCH_MS` | 20000 ms launch-burst sampling window (1 s cadence while armed, both modes; 0 disables) |
| `SURYAPROFILER_STUNE_BOOST_LEVEL` | 10 opt-in stune touch-boost level (1–100) |
| `SURYAPROFILER_STUNE_POLL_MS` | 250 ms opt-in stune worker touch-signal poll cadence |
| `SURYAPROFILER_THERMAL_DEBOUNCE_MS` | 20000 ms thermal-anticipation hot debounce |
| `SURYAPROFILER_THERMAL_STEP_MS` | 15000 ms hold between thermal-anticipation cap steps |
| `SURYAPROFILER_THERMAL_RECOVER_MS` | 30000 ms hold between thermal-anticipation recovery steps |
| `SURYAPROFILER_POWER_SAMPLE_MS` | 3000 ms power sampler cadence while screen-on |
| `SURYAPROFILER_POWER_SAMPLE_OFF_MS` | 30000 ms power sampler cadence while screen-off |
| `SURYAPROFILER_POWER_BUCKET_MS` | 60000 ms power history bucket width |
| `SURYAPROFILER_POWER_RETAIN_MS` | 7 days power history retention |
| `SURYAPROFILER_CPUNOW_MS` | 2000 ms `/proc` CPU sample window (100–10000) |
| `SURYAPROFILER_AM_BIN` | `/system/bin/am` (hibernate kill/stop) |
| `SURYAPROFILER_SVC_BIN` / `SURYAPROFILER_CMD_BIN` | `/system/bin/svc` / `/system/bin/cmd` (Wi-Fi keep) |
| `SURYAPROFILER_PACKAGES_LIST` | `/data/system/packages.list` (render-scale user-app uid guard) |
| `SURYAPROFILER_DEBUG` | host-simulation master switch: `1` forces env overrides even under root (`probe::allow_env_overrides`) |
| `SURYAPROFILER_STATE_DIR` | state-dir override for the engine apply module (`engine/apply/mod.rs`) |
| `SURYAPROFILER_PROC_ROOT` | `/proc` for thread placement (`bridge/affinity/proc.rs`) |
| `SURYAPROFILER_TASKSET_BIN` | `/system/bin/taskset` (thread placement) |
| `SURYAPROFILER_WM_BIN` | `/system/bin/wm` (global display scale) |
| `SURYAPROFILER_TRACEFS_ROOT` | `/sys/kernel/tracing` (on-demand `trace qos` capture) |
| `SURYAPROFILER_NSENTER_BIN` / `SURYAPROFILER_SETPROP_BIN` | `/system/bin/nsenter` / `/system/bin/setprop` (privacy soft apply/unapply) |
| `SURYAPROFILER_PRIVACY_JAR` | real framework jar for the privacy patcher tests (optional fixture) |

## Device E2E status

Passed 2026-11-19/20 (surya, MIUI 14): root/deploy/daemon, profile apply,
sleep/wake, per-app mapping, saver follow, automation, cold-buffer startup
fallback, multi-window probe, R&D input suspend, and true Service OFF stock
restore (no reboot). 0.4.2 additionally verified the universal base on return
from mapped apps (YouTube → Surya/launcher/WhatsApp) and on service restart.
0.5.0 device validation (2026-11-20) covers the 60–63 index migration,
YouTube video keep-custom, camera yield, performance-mode yield, thermal
event log/doctor, and daemon exit restore. 0.6.0 (2026-11-22) re-verified
the full Service OFF UI path (18/18 written, 0 failed, `sconfig=0`), the
sleep→game `core_ctl` 6/6 wake fix, force-stop/stdin-EOF restore, the CLI
single-writer gate, and the deployed-pack/stock `doctor` checks. 0.7.0
(2026-11-22) verified the efficient Game profile through the real daemon:
Epic Seven mapping → `active=game`, `sconfig=61` with the raised thermal
trips; Service OFF → `active=null / last_mode=restore`, `sconfig=0`, stock
CPU, all holds released. 0.7.1/0.7.2 (2026-11-23/24) verified the
foreign-file scanner E2E (`doctor --fix-thermal`), the REA-derived
ownership map, and a full real-game run with Seven Knights
(`sconfig=61`, no MIUI override, base re-assert, stock restore). 0.9.0
(2026-11-24) verified opt-in thread placement (Seven Knights: RenderThread/
UnityGfxDeviceW → cpu6, leave/daemon-exit restore, `affinity.json` empty),
the corrupt-config thermal self-repair, and doctor UFS health. 0.10.0
(2026-11-24) verified per-app render scale (Seven Knights 0.8 →
`mCompatFrame=864×1920`), global display `hd` (720×1600 @320), the combined
576×1280 buffer, and exact force-stop restore to 1080×2400 @400. Reboot
remains covered by the 2026-11-21 run. 0.11.0 (2026-11-26) verified Power
usage on device: live 797 mA/3.51 W matched `current_now=-798645 µA` /
`voltage_now=4403272 µV`, `usb (USB_CDP)` input via uevent, bypass warning
(`input_suspend=1` → discharging, restored 0), 1-minute history/peaks,
screen-off Sleep bucket, per-app/profile rows, Clear, history across Service
OFF/ON, and the 19/19 stock restore with the Power CTA while off.
Phase 0 (same date) verified startup foreground recovery, stale-peek
rejection, the OS single-writer lock, legacy history healing (70 rows → 67
minutes), Power reconnect after SIGKILL, crash-hold recovery, camera yield,
and preservation of MIUI `sconfig=12` through a 19/19 Service OFF restore.

0.12.0 (2026-11-27) verified the privacy system mod: on-device DEX patch of
`services.jar` + `miui-services.jar`, full-reboot bind mount, stock-vs-active
`FLAG_SECURE` screencap (stock failed, active captured the test activity),
soft apply/unapply via `nsenter` + `ctl.restart zygote`, disable/restore
flows, and the per-app developer-options spoof (adb dropped on engage,
restored on leave). Evidence: `docs/PRIVACY.md`, `docs/HISTORY.md`.

0.14.0 (2026-12-05) verified the CPU-floor lifecycle on the custom 4.14.206
kernel: Balance writes 1708800/1939200 with the 576/652 floor staged under
MIUI's 1612800/1843200 QoS; screen-off Sleep runs `powersave` at 576/652
with `sconfig=63`; waking while locked re-applies Balance in under 3 s;
Power Save → Balance raises 1612800/1843200 → 1708800/1939200; Game
`performance` writes 1804800/2304000; Service OFF restore is 18/18 with
`sconfig=0` and `active=null`. `insight cpufreq` was exercised on the real
`time_in_state` nodes. No reboot; the service was left OFF.

0.15.0 (2026-12-05) verified the opt-in stale QoS release on the real app:
with `qos_release=true`, the daemon logged
`qos release: stale MIUI floor 1248000/1248000 kHz -> 0 (profile balance)`
after the 60 s grace, `scaling_min_freq` fell to 576000/652800, and the
cycle repeated after MIUI re-applied the floor. Only `msm_performance.
cpu_min_freq` was written; `sched_boost`, `cpu_max_freq`, `cpu_boost` and
thermal were untouched. The feature is default OFF; the audit device left it
ON with the service running for daily use. No reboot.

0.16.0 (2026-12-06) re-verified the release with the read-back race fix and
the five-minute duty-cycle summary. A 7-minute idle sample on the launcher
(DevCheck force-stopped, load 0.37–1.48) measured floor low 87.6% / high
12.4%, with one 60 s high episode per MIUI re-apply; `time_in_state` delta
was 74.4% at 576 MHz and 13.8% at 1248 MHz (little), 84.9% at 652 MHz and
13.5% at 979 MHz (big). The first five-minute summary logged
`floor low 52% of 21 samples (2 writes, 60 s grace)` (including the grace);
the next logged `floor low 100% of 20 samples (0 writes, 60 s grace)`. A
re-applied floor was released again with no five-minute backoff. Service
left ON; no reboot.

0.17.0 (2026-12-06) added the adaptive release (`qos_release_adaptive`):
3 s touchscreen quiet (`NVT-ts` IRQ sum) + PSI CPU `some avg10 < 5`, with
the 1-minute `load1` guard skipped only when both signals are live. A
7-minute launcher sample measured floor low 100% (210/210); `time_in_state`
delta was 88.1% at 576 MHz / 1.1% at 1248 MHz (little) and 98.8% at
652 MHz / 0.1% at 979 MHz (big). A 16-thread `yes` contention test held the
floor at PSI 38.3% and released at 18:30:10 after PSI fell below 5 with
`load1` still 2.23. `insight uid` and `trace qos` were exercised; the trace
captured the root `perf@2.2-servic` HAL (8 events: 1804/2304 launch,
1248/979 re-apply) and the daemon `surya-prof` (4 releases to 576/652),
high 4286 ms / low 3436 ms / 8 transitions. A physical-tap test is still
pending because `adb input` does not increment the hardware `NVT-ts` IRQ;
the unit tests cover the quiet-window logic. Service left ON; no reboot.

Audit hardening (2026-12-09/10, same device): a full-repo audit's P0/P1
fixes were verified through the real daemon on the user's **rebuilt
custom kernel** (4.14.206 rebuilt 2026-12-08, rebooted before the run).
Balance → `sconfig=60` with `[BAL-SS-CPU6]`, floors 576/652, caps
1708800/1939200; sleep → `63`/`powersave`/`[SLP-SS-CPU6]`, wake re-applied
`60` in ≤3 s; camera yield to `12` (MIUI wrote it, preserved); Game
(Seven Knights) → `61` + `[GAME-SS-CPU6]`, game caps 1804800/2304000
applied and kept on a forced re-plan (the launch-boost QoS masks the cap
until then — pre-existing design, unchanged); the numeric cap-ownership
rule kept a sub-1 MHz external cap winning. Service OFF through the UI
confirm dialog → `restore: ok=true wrote=13 verified=13 failed=0`,
`sconfig=0`, every hold false, thermal config dir empty, no reboot.
Kernel compatibility: the rebuilt kernel dropped the legacy
`kernel.sched_*` knobs, so the first restore failed 5/18 and fail-closed
kept the service ON (rule 9 working); restore now classifies a missing
node as `locked` (the plan's rule) and `doctor` gained the
`kernel_compat` check (5 missing, core surface intact → pass). Service
OFF completed after the fix. Corrupt `state.json` + service OFF +
daemon restart → "state.json is corrupt; scheduling restore" + stock
restore scheduled and the state file rewritten (`active=null`); the
device was left OFF + stock.

## Known open items

- Power usage is read-only and battery-side: while charging, W is net into
  the battery (not wall power); `usb`/`main` input values are reported or
  negotiated and may be limits. On surya the `usb` rail exposes voltage and
  input current only through `uevent` (`REAL_TYPE=USB_CDP`).
- Power history starts at v0.11.0, one-minute buckets with a 7-day ring; the
  current sign is device-specific (negative = charging) and must be
  re-audited on a different fuel gauge.
- Live injection of an orphan `input_suspend=1` was denied by SELinux during
  Phase 0; host tests cover write-ahead/orphan recovery, but the device path
  still needs a policy/permit that allows the injection.
- Multi-window uses a `dumpsys window` probe; re-check after MIUI updates
  (task-line shape may change).
- The `FolkPatch/APatch` superuser must grant the app once; before that the
  first launch shows a deploy error and `ON_RESUME` retries after the grant.
- QS tile placement is not exercised on device (the tile's STOP action path
  is tested through the service).
- A daemon crash (SIGKILL) cannot run the exit restore. Holds persist in
  `holds.json` and are recovered on the next start; `surya-prof restore` is
  the repair path for leftover tuning.
- A Service OFF restore always re-writes three representation-normalized
  keys (`io.scheduler`, `core_ctl.busy_up_thres`, `core_ctl.busy_down_thres`);
  this is idempotent and verified, not drift.
- Thermal takeover is opt-in via `custom_thermal` (default on). A failed
  cleanup keeps the service ON; `surya-prof thermal-clean` repairs a crash
  leftover. Thresholds/evidence: `docs/EVIDENCE-THERMAL.md`.
- Reference-repo audit (2026-11-23): new `doctor --fix-thermal` removes
  foreign ships in `/data/vendor/thermal/config` (other tools' files shadow
  the vendor config at `sconfig=0`) — CLI-only, daemon must be stopped.
  Evidence: `docs/HISTORY.md`.
- Thread placement is implemented (0.9.0) as an **opt-in, default-off**
  bridge: Game-mapped apps only, `UnityMain`/`GameThread` → cpu6–7,
  `UnityGfx*`/`RenderThread`/`RHIThread` → cpu6, captured affinity in
  `affinity.json`, reconciled at startup. It is not per-app configurable yet
  and must stay within the active cpuset (never widen a mask).
- Privacy mod is window-level only: `SurfaceView.setSecure()`/DRM surfaces
  are not patched. The bind mount is volatile; the boot script re-applies it.
  A ROM update invalidates the pinned hashes and the mod stays stock until
  reinstalled. `privacy remove` keeps the manifest/patched copies while the
  live mount is active; a later `install` reuses/overwrites them.
- Hiding developer options can drop adb while a selected app is in front
  (`adb_enabled=0`). This is intentional; the real value is restored on
  leave. Start-up checks in `Application.onCreate` may race the
  `am_proc_start` pre-arm.
- Stale QoS release is **opt-in and experimental** (default off): only
  `msm_performance.cpu_min_freq` is written (to zero), after 60 s of an
  unchanged high floor in idle/browse/locked use (safe), or after 3 s of
  touchscreen quiet + PSI CPU `some avg10 < 5` (adaptive). Game/video/
  camera/phone/split are skipped. The writer is the root QTI perf HAL, so
  the node cannot be blocked; the daemon re-releases after the grace. The
  adaptive 7-minute sample was 100% floor-low; a 16-thread contention test
  kept the floor until PSI fell below 5. `trace qos` attributes writers via
  tracefs `cpu_frequency_limits` (no kprobes needed); `insight uid` shows
  the per-UID frequency mix (shared UIDs carry one of their package names).
  A physical-tap test is pending (`adb input` does not trigger `NVT-ts`).
  The node is not in the stock snapshot, so Service OFF/reboot semantics are
  documented in `docs/OPEN-QUESTIONS.md`.
- Battery insight + battery care (0.13 candidate) is **host-verified only**
  (371 unit, 30 E2E, 66 Kotlin). Device E2E still needs the MIUI
  `dumpsys batterystats` shape, alert notifications, hibernation foreground
  detection and Wi-Fi keep. Design/matrix: `docs/BATTERY-INSIGHT.md`;
  checklist: `docs/DEVICE-E2E.md`. The daemon never samples insight on a
  timer; `wakeups-mark.json` is the only file insight writes.
