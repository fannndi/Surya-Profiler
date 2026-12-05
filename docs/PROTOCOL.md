# Daemon protocol (JSON-lines over stdio)

- **stdin:** commands (app → daemon)
- **stdout:** events (daemon → app), one JSON object per line
- **stderr:** human logs (relayed to logcat under `SuryaProfiler`)
- Closing stdin is the shutdown signal. The daemon releases all holds and
  writes the stock snapshot back before exiting.

Protocol version: **4** (`hello.version`); v3 renamed `bypass_*` to
`input_suspend_*` (old `holds.json` files are read through aliases). v4 adds
the read-only `insight` command/events, the `alert` event and
`animation_ok` in `restored`. 0.14.0 adds the `cpufreq` insight kind/event
and the optional `diag` floor/OPP fields; both are additive v4 fields.
0.17.0 adds the `uid` insight kind/event, `env.psi_cpu_some`, and the
`qos_release_adaptive` config (all additive v4). `trace qos` is a
root-only CLI diagnostic, not a daemon protocol command.
Kotlin constants: `DaemonCommands.PROTOCOL_VERSION`.

## Commands

| `cmd` | Payload | Meaning |
|---|---|---|
| `hello` | — | handshake, daemon replies with `state` |
| `ping` | — | liveness → `pong` |
| `shutdown` | — | graceful exit (closes the restore gate first) |
| `config_changed` | — | reload `config.json` + re-evaluate now |
| `screen` | `on: bool`, `locked: bool` | screen/keyguard state |
| `user_present` | — | keyguard dismissed |
| `fg` | `pkg: string` | foreground event (tests / compatibility) |
| `set_base` | `profile: "powersave"\|"balance"\|"game"` | apply + become universal base |
| `restore` | — | Service OFF: drop applies, release holds, restore stock |
| `diag` | — | diagnostics snapshot |
| `stats` | — | transition history + watchdog totals |
| `power` | `watch: bool`, `window_s?: u64` | power snapshot; `watch=true` also starts live `power_live` samples (default window 24 h, clamped 10 min–7 d) |
| `power_clear` | — | clear power history + all-time peaks, then reply with an empty snapshot |
| `insight` | `kind: "wakeups"\|"topdrain"\|"cpunow"\|"cpufreq"\|"uid"\|"battery"`, `mark?: bool` | on-demand read-only snapshot; `mark=true` saves the wakeup baseline instead |

`set_base` is rejected while a restore is in progress or the service is
disabled. `restore` closes the bridge gate immediately.

## Events

| `event` | Payload | Meaning |
|---|---|---|
| `hello` | `version`, `pid` | first event after startup |
| `state` | `state` object (`screen_on`, `locked`, `multi_window`, `second_window`, `foreground`, `active`, `reason`, `src_pkg`) | visible runtime state changed |
| `applied` | `profile`, `reason`, `ok`, `applied`, counters, `error?`, `ms`, `settle_ms` | apply finished |
| `restored` | `ok`, counters, `saver_ok`, `input_suspend_ok`, `thermal_ok`, `affinity_ok`, `downscale_ok`, `display_ok`, `animation_ok` | Service OFF restore finished |
| `env` | `env` | 30 s telemetry sample (on change) |
| `wakeups` | `snapshot` | kernel wakeup counters (`source`, `base`, `age_s`, `awake_ms`, `rows`) |
| `top_drain` | `snapshot` | `dumpsys batterystats` power/wake-lock rows (`source`, `unit`, `since`, `total`, `rows`) |
| `cpu_now` | `snapshot` | ~2 s `/proc` CPU sample (`elapsed_ms`, `rows`) |
| `cpufreq` | `snapshot` | `time_in_state` residency (`little`/`big`: `at_floor_pct`, `states[]`) |
| `uid` | `snapshot` | `/proc/uid_time_in_state` per-UID residency (`rows[]`: `uid`, `package?`, `total_ticks`, `little`/`big` states) |
| `battery` | `snapshot` | `dumpsys battery` health (`health`, `level`, `temp_c`, `voltage_v`, …) |
| `alert` | `kind`, `title`, `body`, `notify` | temperature/drain threshold; the app posts the notification when `notify` is true |
| `power` | `snapshot` | reply to `power`/`power_clear` (`window_s`, `live`, `current_bucket`, `history`, `peaks`) |
| `power_live` | `sample`, `bucket?` | 3 s screen-on / 30 s screen-off sample while watching; `bucket` is the in-progress minute |
| `diag` | `diag` | reply to `diag` |
| `stats` | `entries`, `heals_*` | reply to `stats` |
| `decision` | `trigger`, `action`, `profile`, `reason` | arbiter trace (tests/diagnostics) |
| `error` | `msg` | non-fatal error |
| `pong` | — | reply to `ping` |
| `bye` | — | graceful exit |

`restored.ok` is true only when the engine restore **and all holds** succeeded
(saver, input-suspend, thermal, thread placement, render scale, display scale,
animation scale). `applied.ok` is false when
a real device had zero written/unchanged keys and every key was locked;
`applied` distinguishes a real apply from a fully locked profile. When
`applied.ok` is false, the optional `error` field carries the first concrete
failure (plan error, rejected key or lock reason) for the app report. Host
simulations (`SURYAPROFILER_DEBUG=1`, no device nodes) keep the all-missing
case successful.

Unknown commands are logged and ignored. Unknown events are non-fatal and
parsed as `DaemonEvent.Unknown`.

## Power payload

All power values are read-only telemetry: the daemon never writes
`power_supply` nodes for this feature. The app sends `power` when the Power
screen opens/changes window, and `power {watch:false}` when it leaves.

Units and sign:

- `current_ua`: µA, device sign — **negative = charging, positive =
  discharging** (verified 2026-10-09/22 with `input_suspend`).
- `voltage_uv`: µV. Battery-side power = `abs(current_ua) × voltage_uv /
  1e9` mW. While charging this is net into the battery, not wall power.
- `input` is a charger rail (`usb`/`main`/…) when the kernel exposes one;
  values are reported/negotiated, never measured wall power. On surya the
  `usb` rail has no `voltage_now`/`current_now` files: the probe parses its
  `uevent` (`VOLTAGE_NOW`, `INPUT_CURRENT_NOW`, `REAL_TYPE`) and falls back
  to `main`'s `input_voltage_settled`/`input_current_settled`; `kind` carries
  `USB_CDP`/`USB_PD`/`Main` when reported.
- `input_suspend` is the R&D bypass node (read-only here; the bridge owns
  the write). `charge_enabled` is the framework charge guard
  (`battery_charging_enabled`), also read-only.

Sampler: **3 s screen-on / 30 s screen-off**. History is one-minute buckets,
append-only in `<state_dir>/power-history.jsonl`, seven-day retention,
all-time peaks in `power-peaks.json`. Each tick carries its wall-clock capture
time and actual elapsed time; a screen-state change wakes the sampler and
starts a fresh interval so a long screen-off gap is never attributed to the
new foreground. Gaps longer than two bucket widths remain visible as missing
coverage instead of fabricating usage. A clean daemon exit stops and joins the
sampler before closing the in-progress bucket; a SIGKILL loses at most that
minute. `power_clear` removes history, peaks and atomic-write temporaries; it
reports an error unless every path is gone.

Buckets may carry additive, backward-compatible `start_ms`, `end_ms`,
`energy_mwh` and `segment_id` fields. Legacy rows omit them. Distinct partial
segments with the same minute anchor are duration-weighted and merged on load;
a replay of the same `segment_id` is deduplicated rather than counted twice.

```json
{"event":"power","snapshot":{"window_s":86400,
  "live":{"t_ms":1700000000000,"pct":78,"status":"charging",
          "current_ua":-1240000,"voltage_uv":4120000,"temp_c":32.4,
          "charge_counter_uah":3980000,"charge_full_mah":5008,
          "cycle_count":34,"input_suspend":false,"charge_enabled":true,
          "input":{"name":"main","online":true,
                   "voltage_uv":9000000,"current_ua":1500000},
          "screen_on":true,"pkg":"com.foo","profile":"game"},
  "current_bucket":{"t_ms":1700000000000,"pct":78,"avg_ua":-1240000,
    "min_ua":-1600000,"max_ua":-900000,"avg_uv":4120000,
    "avg_temp_c":32.4,"max_temp_c":33.1,"screen_on":true,
    "dur_ms":60000,"samples":12,"pkg":"com.foo","profile":"game",
    "start_ms":1700000000000,"end_ms":1700000060000,
    "energy_mwh":-49.6,"segment_id":"power-1234-1700000000000-0"},
  "history":[],
  "peaks":{"charge":{"ua":-2000000,"uv":4100000,"t_ms":1,"pct":60}}}}
```

`power_live` carries the same `sample` plus the current (partial) `bucket`.
Live updates replace the same `segment_id`; legacy rows merge by minute.
`window_s` is clamped to 600–604800. `history` is filtered to the requested
window; `peaks` is all-time until Clear.

Aggregation rules: package attribution uses the daemon's **last real
foreground** package and only when the screen is on and unlocked; profile
attribution uses the active profile (including `sleep`). A bucket is
`screen_on` when most of its elapsed time was; charge sessions, per-app and
per-profile averages are derived client-side from the bucket list (duration
weighted). Unknown/unattributed time contributes to total duration and wins
ties, so a short contextless startup partial cannot overwrite a long
attributed partial. Peaks pair a bucket's extreme current with that bucket's
average voltage; this is documented so a peak watt is not mistaken for a
sample-exact value.

**Scenario label (additive v3, 0.12.0):** samples and buckets carry an
optional `scenario` string from the daemon's read-only observer:
`sleep`, `lock`, `split`, `float` (MIUI floating/PiP-like window),
`game`, `video`, `short` (short-form), `nav`, `browse`, `idle`. Legacy rows
omit the field (parsed as `None`); aggregation is duration-dominant with the
same unknown-wins rule, and screen-off buckets always carry `sleep`.
Classification never writes a node and never takes a scenario away from
MIUI.

## Insight payload

`insight` jobs are **read-only** and on demand; the daemon never samples them on
a timer. `wakeups` reads `/sys/class/wakeup/wakeup*/{name,active_count,
wakeup_count,total_time_ms,prevent_suspend_time_ms}` and aggregates rows with
the same name. `mark=true` stores a baseline in `<state_dir>/wakeups-mark.json`;
a later snapshot subtracts it and reports `base="mark"` + `age_s`. A boot-id
change invalidates the mark. `top_drain` parses `dumpsys batterystats
--charged` (`Estimated power use (mAh)`, fallback `All partial wake locks`);
`cpu_now` samples `/proc/<pid>/{stat,status}` over ~2 s; `cpufreq` reads
`policy{0,6}/stats/time_in_state` plus the policy floor/current nodes and
reports per-frequency percentages and `at_floor_pct`; `uid` reads
`/proc/uid_time_in_state` (10 little + 14 big columns), splits at the policy
frequency tables, and reports the top 30 UIDs with the little/big mix and
the most-used frequency; UID→package names come from
`cmd package list packages -U` (a shared UID carries one of its packages);
`battery` parses `dumpsys battery`. The app owns the notification;
`alert.notify=false` is an informational line (for example a cleared
temperature warning).

## Diagnostics payload

`diag.diag` carries the config, env snapshot, watchers, holds, the newest
`thermal_events`, `miui_sp_game`, the read-only usage `scenario` +
`floor_regime` (`floorless`/`pin`/`boost`), the active profile's
`profile_floor_*_mhz`, the MIUI `msm_floor_*_mhz`, the lowest advertised
`lowest_opp_*_mhz`, storage health (`storage_life`,
`storage_eol`, raw UFS hex), `downscale_held/apps`, `display_held/preset` and
`recent_logs` — the last ~120 daemon
log lines (oldest first, `<utc> <tag> [component] message`; `tag`
E/W/I/D). The `holds` object also exposes `affinity_held`, `affinity_app`
and `affinity_threads` for the opt-in thread placement.

## Config keys (schema 3)

| key | default | Meaning |
|---|---|---|
| `enabled`, `dynamic`, `custom_thermal` | true | service / app mapping / thermal takeover |
| `base_profile` | `"balance"` | universal base (`powersave`/`balance`/`game`) |
| `app_map` | `{}` | package → profile (user profiles only) |
| `rnd_input_suspend` | false | R&D: suspend charger input while the service runs |
| `freq_floor_audit` | true | re-assert the profile CPU floor when an external writer pins it high (yields to MIUI performance mode; backs off 30 s→300 s when a re-assert does not stick) |
| `qos_release` | false | experimental: after a stale `msm_performance.cpu_min_freq` hold (60 s unchanged, idle/browse/locked, no Game/video/camera/phone/split, low load) write only that node to zero. Never `cpu_max_freq`/`sched_boost`/`cpu_boost` |
| `qos_release_adaptive` | false | with `qos_release` on: release after 3 s of touchscreen quiet (`NVT-ts` IRQ sum) + PSI CPU `some avg10 < 5`; a recent touch or contention keeps the floor; the 1-minute `load1` guard is skipped only when both signals are live |
| `thread_affinity` | false | opt-in Game thread placement: pin Unity/Unreal main+render threads while a Game-mapped app is foreground; restore on leave/screen-off/lock/Service OFF |
| `app_downscale` | `{}` | per-app render scale (`cmd game downscale`), canonical `0.3`–`0.9`; prior captured/restored |
| `display_scale` | `"off"` | optional system-wide 20:9 preset: `80`, `75`, `70`, `hd`, `hd-compact`, `60`, `50`; exact `wm size`/density restored on Service OFF |
| `log_level` | (env) | `error`/`warn`/`info`/`debug`; the env var `SURYAPROFILER_LOG` seeds the default, a config `log_level` (when present) overrides it — applied live on every config reload |
| `temp_warn`, `temp_warn_c` | false, 45.0 | read-only battery temperature warning; clears 3 °C below the limit |
| `drain_alert`, `drain_alert_rate` | false, 1.5 | screen-off drain report; notify at ≥1 h, ≥2% lost and ≥ the rate |
| `animation_scale` | `"off"` | optional `"75"`/`"50"` Settings.Global animation hold, captured/restored |
| `hibernate_apps`, `hibernate_min`, `hibernate_mode`, `hibernate_pkgs`, `protected_apps` | false, 5, `kill`, `{}`, `{}` | opt-in background app hibernation after screen-off; `kill` = background processes only, `stop` = force-stop |
| `wifi_keep` | false | keep Wi-Fi on while the screen is off (only when it was on at screen-off) |
