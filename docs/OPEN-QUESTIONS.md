# Open questions / R&D lanjutan

Hal yang belum cukup bukti dan perlu diputuskan sebelum implementasi final.

> **Slim build (2026-11-20):** the product scope is now Device Profile +
> Apps Profile only. DND, refresh-rate follow, charge limit, bypass policy,
> battery/thermal guards, quiet hours, backup, jank boost, maintenance, MIUI
> performance mirror and game checker were removed. Open questions about
> those features are archived/out of scope. The 2026-11-28 battery-insight/
> care addition (section 19) is opt-in and does not re-open those surfaces.
>
> **Resolved in the 2026-11-19/20 E2E:** app install + APatch root grant,
> binary deploy, FGS/daemon start, 3 profile applies + sleep, per-app
> mapping, saver follow, automation API, cold-buffer startup fallback,
> multi-window detection, R&D input suspend, and true Service OFF stock
> restore (no reboot). See
> [DEVICE-E2E-2026-11-19.md](HISTORY.md).

## 1. Multi-window detection — resolved 2026-11-20

- Split screen sintetis (Chrome atas + Settings bawah) dibuat lewat
  `am stack move-task`; screenshot membuktikan dua pane benar-benar tampil.
- `ProcessMonitor` tetap diam untuk split ini (konfirmasi bahwa jalur MIUI
  tidak cukup), tetapi `dumpsys window` memuat kedua task:
  `visible=true mode=split-screen-primary/secondary` + `A=<uid>:<pkg>`.
- Implementasi: daemon melakukan probe `dumpsys window` saat foreground
  berubah dan setiap 5 tick supervisor (15 s); parser hanya menerima satu
  pane primary + satu pane secondary yang keduanya visible.
- Device-verified: `bridge: multi-window ON (com.android.settings)` →
  `-> balance (multi-window)`; keluar split → `multi-window off` → base
  kembali. Unit test parser ditambahkan.
- Catatan: uji dengan gesture Recents milik user tetap disarankan setelah
  update MIUI; struktur `dumpsys window` bisa berubah.

## 2. Jank detection — removed from scope (2026-11-20)

- `Choreographer: Skipped N frames!` belum muncul pada uji swipe Chrome.
- Perlu app/game yang benar-benar jank, atau `dumpsys gfxinfo` polling.
- Keputusan 0.2: jank boost dihapus dari produk.

## 3. Power mode / floor

- `PowerKeeper` `mPowerMode=2`; mode 1/3 mapping internal. Belum diuji apakah
  power mode 3 (saving) menurunkan floor `msm_performance`.
- Jika ya, apakah kita boleh menawarkan tombol "Power mode" (MIUI-owned) atau
  hanya menampilkan status?
- Untuk sekarang: jangan menulis `msm_performance`/power mode. Profil hanya
  bekerja di dalam floor.
- **Update 2026-11-24:** model floor diperbarui — pin screen-on MIUI itu
  overlay berbatas (wake ~10 s, launch ~40 s; MIUI memulihkan floor
  sebelumnya saat release). Yang belum teridentifikasi: komponen persis
  yang menulis pin 1248000/979200 (perfd via PowerKeeper kemungkinan
  besar) — audit 0.8.0 mencatatnya di log, dan sentinel menegakkan floor
  hanya saat screen-off.

## 4. Refresh helper — removed from scope (2026-11-20)

- SF 1035 terbukti; per-app 60 Hz applied live (`mActiveModeId=3`,
  `user_refresh_rate=60`) and restored to 90 on exit.
- Dex `setScreenEffect(24)` masih mencetak error theme_config dan tidak
  terlihat di log HAL; SF transaction is sufficient for the panel.
- Masih perlu dicek: apakah MIUI Settings UI tetap konsisten setelah SF 1035,
  dan apakah `peak_refresh_rate`/`miui_refresh_rate` perlu ikut di-capture/
  restore (saat ini hanya `user_refresh_rate` yang di-hold).

## 5. Game mode / thermal tgame — resolved 2026-11-20

- Tidak ada Joyose/GameTurbo package; `sconfig=0` (normal).
- Launch Epic Seven tidak mengubah `sconfig`; Game Turbo tidak memilih
  `tgame` di build ini.
- Semua config vendor berhasil didekripsi dengan `mi-thermal-crypt`
  (AES-128-CBC, key/IV `thermalopenssl.h`); hasilnya identik dengan vendor.
- `thermal-tgame` bukan upgrade CPU sustained: cap cpu6 tetap 1209600 @50 °C,
  ditambah cap cpu0 1324800 @53 °C dan LCD lebih awal.
- `sconfig=10` (nolimits) melepas cpu6 ke 1843200, tetapi menambah cap cpu7/
  GPU dan menghapus CCC/LCD; bukan daily driver.
- Runtime override `/data/vendor/thermal/config` bisa (map+config harus
  terenkripsi), tetapi **tidak dipakai app**.
- Keputusan 0.3: app hanya membaca telemetry.
- 0.4.0: custom takeover per profile (private `sconfig` 20–23), dengan stock
  fallback, yield ke camera/phone/ARVR, dan Service OFF restore. Detail:
  [THERMAL-MIUI14.md](EVIDENCE-THERMAL.md).

## 6. Profile values

- Semua nilai di `PROFILE-DESIGN.md` masih draft.
- Perlu apply/verify penuh dan cek:
  - `scaling_max_freq` saat transisi screen on/off;
  - drift setelah app launch/thermal;
  - efek cpuset `0-7` untuk game (stock foreground 0-2,4-7);
  - efek `cpu_boost.input_boost_freq`;
  - efek `schedutil.hispeed` di atas floor.
- Perlu benchmark baterai/thermal sederhana (10 menit A/B) setelah kandidat
  stabil.

## 7. App/Android 12 lifecycle

- FGS start dari background: `ForegroundServiceStartNotAllowedException`.
- `PendingIntent` mutability (API 31).
- Notification trampoline (API 31).
- MIUI Autostart + battery saver "No restrictions" + phantom process killer.
- Perlu uji app shell nyata (belum ada kode app).

## 8. Root/APatch lifecycle

- Daemon app-spawned dengan stdin pipe vs detached root process.
- Perlu uji:
  - app FGS -> `su -c miui-ft serve` -> EOF saat app mati;
  - MIUI memfreeze app (millet) saat background;
  - APatch prompt/deny;
  - restart storm.

## 9. Catalog additions

- Perf HAL 2.2 punya node baru (`uclamp`, `sched_prefer_idle`,
  `sched_task_unfilter_period`, dll). Belum dievaluasi.
- Untuk v1, jangan tambah node baru tanpa evidence + nilai profil yang jelas.
- Perlu audit owner map lengkap (boot + runtime) untuk build MIUI 14 ini.

## 10. Naming / packaging decisions — resolved for v0.1.0

- Package: `com.suryaprofiler`
- Binary: `surya-prof`
- State dir: `/data/adb/suryaprofiler`
- App label: `Surya Profiler`
- Deploy path: `/data/local/tmp/suryaprofiler/surya-prof`

## 11. Thermal index collision — resolved v0.5.0

- PowerKeeper `ThermalSwitchHandler` uses base IDs 0–25 plus offsets
  `+30/+100/+200/+500`; its package map maps YouTube to 21 and camera to 12.
- Custom indices moved from 20–23 to **60–63**; v0.4.x is migrated on the
  first sync. The map is generated from `/vendor/etc/thermal-map.conf`.
- Yield policy: camera/phone/ARVR/performance yield; video/game/benchmark/
  unknown keep the active Device Profile.
- Open: confirm on device that MIUI actually writes 21/121 for YouTube on
  this boot, and that `thermal-global-mode` changes with the MIUI performance
  tile. Host tests cover the state machine.

## 12. Scheduler / WALT — RESOLVED 2026-11-21 (absent)

- See [SCHEDULER-MIUI14.md](EVIDENCE-DEVICE.md) and
  `scripts/audit_walt.sh`. Resolved by the 2026-11-21 device probe: the
  WALT nodes (`sched_window_stats_policy`, `sched_ravg_hist_size`,
  `sched_restrict_tasks_spread`, `sched_small_task`, per-CPU
  `sched_mostly_idle_*` / `sched_prefer_idle`) **do not exist** on kernel
  4.14.190-perf-g75201eeb4293. Only `sched_load_boost` exists (perf-HAL/
  ROM-owned, forbidden) and `sched_time_avg_ms` (already cataloged).
- The draft candidate matrix in SCHEDULER-MIUI14.md is dead for this
  build; no profile values will ship from that track.

## 13. New findings from the 2026-11-21 battery/perf R&D

- The screen-on CPU floor (`msm_performance` 1612800/1843200) is
  **interaction-scoped**, not a constant screen-on property — adb-driven
  sessions run floor-less. RUNTIME-BEHAVIOR.md carries the correction.
- `charge_counter` quantizes (~51 mAh steps); gfxinfo cannot see
  Chrome's renderer or game GL surfaces. Full details, harness patterns
  and per-profile verdicts:
  [RND-BATTERY-PERF-2026-11-21.md](HISTORY.md).

## 14. Thread placement (Fase 6) — implemented 0.9.0, opt-in

- **Implemented:** `bridge/affinity/` + `thread_affinity` config key
  (default off). While a Game-mapped app is in front: `UnityMain`/
  `GameThread` → cpu6–7 (`c0`), `UnityGfx*`/`RenderThread`/`RHIThread` →
  cpu6 (`40`). Captured per-tid masks in `affinity.json`, restored on leave,
  screen off, lock, Service OFF and daemon exit; orphans reconciled at
  startup. Never widens a mask; if the app re-pins a thread, our record is
  dropped and the thread is yielded for that app session (no re-pin fight).
- **Device evidence (2026-11-24, Seven Knights):** `RenderThread` and
  `UnityGfxDeviceW` moved to cpu6; `UnityMain` was already on 6-7 without
  our write, so it is left alone. Leave/exit restored 4/4 captured masks and
  cleared `affinity.json`.
- **Open:** per-app presets/masks (the current rule table is global for
  Game-mapped apps); an A/B power/fps run for the pin (the 0.7.0 Game
  profile numbers still stand); games that self-pin render threads may see
  little benefit. No new catalog/sysfs surface.

## 15. Render scale / display scale — implemented 0.10.0

- **Per-app render scale:** `cmd game downscale` hold, prior capture from
  `dumpsys platform_compat`, restored on unmap/Service OFF/exit. Device
  verified 0.8 on Seven Knights (`mCompatFrame=864×1920`), 0.65 layout test
  on Chrome (`inner` unchanged, DPR 2.5→1.625).
- **Global display scale:** exact 20:9 presets; `hd` = 720×1600 @320
  (vendor 720p density), `hd-compact` = 720×1600 @267 (same 431dp layout as
  native 400/1080); exact original size/density restored on Off/Service OFF.
  Device verified `hd` and combined 576×1280; restore to 1080×2400 @400.
- **Power R&D (60 s):** GPU-bound Chrome stress −29% at native+0.65 and −41%
  at 720p+0.8; Seven Knights −27% at native+0.8 and −36% at 720p; TikTok
  neutral (GPU ~8%→4%, decode/network/panel dominated).
- **Open:** 3–5 min A/B for the shipped ratios; MIUI Game Turbo can write a
  different downscale (foreground re-check re-asserts); global display
  reboot/persistence needs a device run; per-app 65/70 choice for video apps
  is user preference, not a guaranteed battery win.

## 16. Power usage — implemented 0.11.0 (device-verified)

- **Read-only:** 3 s screen-on / 30 s screen-off sampler; one-minute buckets;
  7-day `power-history.jsonl`; all-time `power-peaks.json`; clear; clean-exit
  flush. No charge/limit/guard writes.
- **Units:** battery-side `current_now × voltage_now`; negative current =
  charging. While charging this is net into the battery, not wall power.
  `usb`/`main` input rails are shown only when the kernel exposes them and
  are labelled as reported/negotiated, not measured wall power.
- **Attribution:** profile every sample (including Sleep); app only when
  screen-on and unlocked. Multi-window buckets use the daemon's primary
  foreground package; this is an approximation.
- **Device-verified 2026-11-26:** live 797 mA / 3.51 W at 85% matched
  `current_now=-798645 µA` / `voltage_now=4403272 µV`; `charge_counter`
  exists (3,731,030 µAh) and is quantized, so it is only a rough estimate;
  `usb` has no `voltage_now`/`current_now` files — its `uevent` reports
  `VOLTAGE_NOW=4748096`, `INPUT_CURRENT_NOW=1317690`,
  `REAL_TYPE=USB_CDP`, and `main` has `input_*_settled`; the probe uses
  those fallbacks. `input_suspend=1` flips to discharging, the warning
  appears, and the switch restores 0. Screen-off produced a 60 s bucket
  with `screen_on:false`, `profile:"sleep"`, 2 samples (deep-sleep cadence).
  Per-app/profile rows (2-minute filter), peaks, Clear, and history across
  Service OFF/ON all verified. `docs/HISTORY.md` has the full table.
- **Open:** the 7-day trim has not been run for a week yet (unit-tested);
  `battery_charging_enabled=0` was not exercised on device (read-only
  detection path); a different fuel gauge may use the opposite current sign
  and needs a fresh audit. Short charge/usage switches inside one minute are
  averaged in the chart (live card + peaks keep the extremes).

## 17. Phase 0 safety + telemetry integrity — resolved 2026-11-26

- Startup peek/sequencing, periodic foreground fallback, lock-screen base,
  two-phase saver/thermal sync, offset-safe thermal release, stricter-cap
  preservation, orphan input-suspend recovery, durable write-ahead holds and
  the `flock` single-writer guard are implemented and host-verified.
- Power elapsed-time aggregation, same-minute merge/replay dedupe, legacy
  history healing, zero-duration extrema, peak reconciliation, fail-closed
  Clear and reconnect-aware UI are implemented.
- Device final build verified history healing (70 rows → 67 minutes), Power
  reconnect after SIGKILL, crash-hold recovery, camera yield and MIUI
  `sconfig=12` preservation through a 19/19 Service OFF restore. See
  `HISTORY.md` → `PHASE-0-2026-11-26.md`.
- Still open: live orphan `input_suspend=1` injection was SELinux-denied;
  host coverage exists, device re-test needs a permitting policy.

## 18. Scenario-aware optimization + cross-scenario A/B — observer done 2026-11-26

- **Done (read-only `ScenarioObserver`):** `daemon/observer/` classifies
  sleep/lock/split/floating/game/video/short-form/navigation/browsing/idle
  from media sessions, split/floating windows, MIUI's own `sconfig` choice
  and package tables, and labels every Power bucket (`scenario` field,
  additive v3). Power Screen has a "By scenario" card; `diag` reports the
  scenario + floor regime (floorless/pin/boost). Evidence:
  [HISTORY.md](HISTORY.md) → `SCENARIO-OBSERVER-2026-11-26.md`.
- Still MIUI-owned: refresh/DFPS, CPU screen-on floors, thermal safety
  scenarios, power mode. Power telemetry stays read-only and no scenario
  takes tuning away from MIUI.
- **Next:** controlled A/B runs with the existing Power history per scenario
  (user-approved device matrix: YouTube + PiP, TikTok, Chrome, Google Maps,
  Seven Knights, split-screen and Sleep; navigation needs one manual Start
  tap to capture `sconfig` 19) and, only if the data shows a benefit,
  user-owned scenario→profile mapping (default off).

## 19. Battery insight + battery care — host-only 2026-11-28

- **Implemented:** read-only wake sources/top drain/CPU now/battery health,
  temperature + screen-off drain alerts, animation-scale hold, selected-app
  hibernation, and the screen-off Wi-Fi keeper. Protocol v4, config schema 3.
- **Open:** device E2E for the `dumpsys batterystats` shape, the
  `alerts` notification channel, hibernation’s foreground detection, and
  Wi-Fi keep’s user-off ambiguity. See `docs/BATTERY-INSIGHT.md`.
- **Deferred:** screen-off location/BT/data/NFC/5G (call/audio/tethering
  exceptions + restore ledger), app standby buckets, F2FS/dex2oat/cache.
- **Rejected for now:** charge pause/bypass, heat guard, refresh rate,
  cpuidle/UFS PM, RAM/zram/LMK, Doze/GMS/debloat. They conflict with the
  ownership rules or were removed from product scope; revisit only with a
  new device-evidence section.

## Privacy system mod — open items (2026-11-27)

- **Window-level only.** `SurfaceView.setSecure()`/DRM secure surfaces are not
  patched; Netflix/Widevine L1 and some video apps can still black out. A
  `framework.jar` patch was prototyped conceptually but deliberately not
  shipped (boot-image/DRM risk). Revisit only with a device test matrix.
- **`adb_enabled=0` drops adb** while a selected app is in front. Intended for
  anti-detection, but it breaks a live `adb` session. Decide whether to add a
  "keep adb while charging/USB" exception or leave it explicit.
- **Start-up race.** The `am_proc_start` pre-arm writes the three settings
  before the first activity resume, but an `Application.onCreate` check can
  still win. Framework-level `Settings.Global` spoofing (Android 17 style)
  is the robust alternative; not implemented.
- **Cleaning stale selected packages.** The app picker now shows
  "Not launchable" rows for uninstalled selections; consider auto-pruning on
  save or a "Clear all" action.
- **Removed mod keeps 24 MB of patched copies.** `privacy remove` keeps them
  while the live mount is active (status needs the hashes). Add a purge
  command for users who want the space back after `unapply`.
- **ROM updates** invalidate the pinned hashes; the app reports `reason` and
  the boot script stays stock. The on-device patcher is generic by class +
  method name, but `install` is hash/build-gated; a new build requires
  updating the pinned constants (and a rebuild) before it will run. Consider
  a user-confirmed "patch this new build" path after an OTA.

## 0.13 audit follow-ups (2026-12-05)

- **Battery insight/care device matrix is still host-only.** Needs the MIUI
  `dumpsys batterystats` shape, alert notifications, hibernation foreground
  detection and Wi-Fi keep on the real build before the 0.13 checklist can
  be called complete.
- **Stock capture quiescence is bounded, not perfect.** The first
  `stock.json` waits up to 5 s for `msm_performance.cpu_min_freq` to read 0.
  If a boost lasts longer, the capture falls back to the live value (restore
  still writes a valid floor); a fresh boot/clean state dir is the reliable
  way to re-seed.
- **AutomationReceiver stays exported without a custom permission.** The
  documented Tasker/MacroDroid/`adb` callers need it; it only changes the
  base Device Profile, rejects non-explicit broadcasts and validates the id.
  Revisit if a safe shared-token/permission path can keep adb working.
- **Bridge holds still serialize subprocess IO.** `diag` is non-blocking
  (`try_lock` + cache), but a Service OFF release can wait behind an
  in-flight thermal select / `wm` command. It is bounded by the subprocess
  timeouts; splitting the state lock would be the next step if it becomes
  visible.
- **Audit device kernel was 4.14.206 (custom).** Re-verify the 4.14.190
  stock-kernel evidence after returning to stock; no reboot was performed in
  this audit.

## 0.14.0 CPU floor follow-ups (2026-12-05)

- **300000 is advertised but never used.** `scaling_available_frequencies`
  and `cpuinfo_min_freq` list it on both policies, while `time_in_state` shows
  0/1 ticks. 0.14.0 uses the lowest *used* OPP (576000/652800) and does not
  write 300000. Revisit only if the kernel or MIUI starts selecting it.
- **MIUI QoS still wins while held.** The app can stage its floor underneath
  the boost and repair a stale floor after release, but it cannot lower an
  active `msm_performance` floor without violating hard rule 1.
- **Game governor `performance` is logical, not benchmarked.** It pins at the
  full caps and the Game thermal config limits sustained heat; if a future
  session shows thermal throttling hurting FPS, switch Game to `schedutil`
  with `hispeed=max` and load 80/75 (one-line pack change, no reboot).
- **Power Save/Sleep `powersave` pins at the floor.** That is intentional for
  battery; a user who wants a responsive Power Save can use Balance. A
  screen-off media stress test would be the next check if audio glitches.
- **Wake evaluation** now runs on `screen on`/`user_present`; the old
  12 s supervisor window is gone. If MIUI emits both events plus a foreground
  event, the rapid evaluates are coalesced by the worker.
- **Battery insight/care device matrix** is still pending (separate 0.13
  checklist); 0.14.0 only adds the read-only `cpufreq` insight.

## 0.15.0 stale QoS release follow-ups (2026-12-05)

- **Opt-in and default OFF.** `qos_release=true` writes only
  `msm_performance.cpu_min_freq=0` after 60 s of an unchanged high floor in
  idle/browse/locked use. Game/video/camera/phone/split and high load are
  skipped. The normal catalog guard still rejects the node.
- **MIUI re-applies the floor on wake/some taps.** The daemon releases it
  again after the grace; this is a bounded loop (one write per 60 s
  episode), not a tight fight. A failed write backs off 5 min.
- **No stock restore for the node.** `cpu_min_freq` is not in the stock
  snapshot; Service OFF leaves it at 0 until MIUI/reboot. A reboot resets
  the module parameter. This is intentional for the opt-in feature; document
  it in the UI (the toggle is experimental).
- **Target is 0, chosen for maximum release.** The policy min stays
  576/652, so the CPU idles at the profile floor; the node merely stops
  raising it. If a future profile uses 300000, 0 would allow it.
- **SELinux/daemon context.** The daemon runs `u:r:magisk:s0` and the write
  succeeded without a policy change; a future ROM may deny it. The feature
  logs the failure and backs off.
- **Load/thermal guards** use `load1 < 1.5` and the observer scenario. A
  heavy benchmark misclassified as idle could have its floor released; the
  toggle is off by default and the user can disable it.

## 0.16.0 QoS release telemetry follow-ups (2026-12-06)

- **The writer is the root QTI perf HAL**
  (`vendor.qti.hardware.perf@2.2-service`, UID 0, sysfs). The node is
  `0644 root:root`; `chmod` cannot block the HAL. The daemon can only write
  `cpu_min_freq=0` again (last write wins).
- **Read-back race fixed.** An accepted write no longer arms the five-minute
  backoff when the HAL re-applies the floor before the read-back. Backoff is
  only for a failed write. The 0.16.0 7-min sample had two accepted writes
  and no five-minute stall.
- **60 s grace cost.** One 5-min summary (including the grace) logged 52%
  floor-low; the next (no re-apply) 100%. The 7-min sample was 87.6% low /
  12.4% high, with a ~60 s high episode per MIUI re-apply. The opt-in
  aggressive 3 s re-release would cut that episode to 3–6 s; it is not
  enabled by default.
- **Idle max cap is deferred.** The residency delta shows only 5.9% at the
  1708 MHz little cap and 0.7% at 1939 MHz big; the instantaneous
  `scaling_cur_freq` is biased by the adb shell. The min floor is the
  dominant lock; an idle max cap would target a small remainder.
- **DevCheck bias.** `flar2.devcheck` in the foreground uses ~16% CPU and
  polls sysfs; it keeps the little cluster high and makes `scaling_cur_freq`
  look locked. Close it for measurements; use `time_in_state`.
- **Service OFF/reboot semantics unchanged.** `cpu_min_freq` is not in the
  stock snapshot; Service OFF leaves it at 0 until MIUI/reboot. The module
  parameter resets on reboot.

## 0.17.0 adaptive release follow-ups (2026-12-06)

- **Physical tap test pending.** The adaptive gate uses the hardware
  `NVT-ts` IRQ; `adb shell input tap/swipe` injects at the framework/uinput
  level and does **not** increment that IRQ. The state machine is unit-tested
  and the host E2E covers quiet/PSI, but the on-device tap/scroll release
  needs a human touch. `sendevent` on `/dev/input/event1` would inject an
  evdev event but still not the hardware IRQ.
- **The 3 s quiet is sampled at the 3 s supervisor tick**, so the effective
  release is ~3–6 s after the last touch (touch detected on the next tick,
  release on the following one). The trace run observed a 0.85–1.3 s
  release when the quiet window was already satisfied by an old touch.
- **PSI threshold 5%** is a constant (`PSI_RELEASE_MAX`). 16× `yes` on
  eight cores reaches ~38%; a light launch does not. If a future load
  pattern sits near 5%, tune it or make it configurable.
- **`load1` skipping:** with both touch and PSI live, the adaptive path
  skips the lagging 1-minute load guard; safe mode and the adaptive
  fallback keep `load1 < 1.5`. A heavy burst can therefore release once PSI
  falls, while `load1` is still high.
- **Per-UID labels:** `/proc/uid_time_in_state` is per UID, not per package;
  shared UIDs (1000 system, 0 root, 10110 GMS) display one of their package
  names. The UID is the reliable identity.
- **Tracefs:** `trace qos` creates/removes an isolated instance; tracefs
  prints `<...>` for some task headers, resolved through `/proc/<pid>/comm`
  for live writers. No kprobes/function tracer/debugfs exist on this kernel.
  If a future ROM denies tracefs writes to `u:r:magisk:s0`, the command
  fails closed; `perfetto`/`atrace` remain the fallback.
- **Safe mode unchanged:** `qos_release` without adaptive still waits 60 s
  of an unchanged high floor and keeps the `load1 < 1.5` guard.
- **Next experiment (0.18 candidate):** `core_ctl` active_cpus was 6 at
  low load (`min 4/max 6`, busy thresholds 55/35; no writable `boost` node).
  Do not tune it without a controlled A/B; the current UID/trace telemetry
  is the input.
