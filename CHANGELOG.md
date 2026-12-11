# Changelog — Surya Profiler

> 2026-11-24: the `research/` tree was consolidated into `docs/`
> (`EVIDENCE-DEVICE`, `EVIDENCE-THERMAL`, `HISTORY`, `OPEN-QUESTIONS`);
> older entries below still name the original paths.

## 0.18.0 — in progress (SoC efficiency phase 1)

### Launch-settled QoS release

- A real foreground change while the panel is on arms a 20 s **launch
  window** (opt-in QoS release; both safe and adaptive modes) during which
  the sampler runs at a 1 s cadence instead of 15 s/3 s. The PSI/touch
  gates and the safe grace still decide *whether* to release; the window
  only decides *when* the state machine looks. Game/sleep profiles and
  game-mapped packages never arm it.
- Device E2E (surya, no reboot): ChatGPT launch armed the window at
  10:50:00.870 and released MIUI's 1804800/2304000 launch floor at
  10:50:01.647 — **0.8 s after the launch event** (previously ≥3–6 s in
  adaptive, 60 s+ in safe mode). Read-back 0/0, sconfig and the base
  profile untouched. `SURYAPROFILER_QOS_RELEASE_LAUNCH_MS` tunes the
  window (0 disables).
- Module split for the 300-line cap: the state machine moved to
  `qos_release/state.rs` (with `observe_touch` folded in; `input.rs`
  dropped), the module root keeps the doc, types and re-exports. 6 new
  unit tests cover the window (cadence, expiry, disable, reset, adaptive
  gates still applying, safe grace still applying).

### GPU lever set audit (S2)

- Live verification found the GPU levers already cataloged **and in use**:
  balance caps the GPU at `max_pwrlevel=1` (650 MHz of 800), game at 0
  (full), powersave/sleep at 5 (267 MHz); the live `max_pwrlevel` mtime
  matched the profile apply. The deeper knobs (`idle_timer`, kgsl
  `devfreq/{min,max}_freq`, `ifpc`/`bus_split`, gpubw/bus-DCVS floors)
  stay **guarded/uncataloged by design** — the 2026-11-21/22 R&D rounds
  measured no win for them (EVIDENCE-THERMAL). No new GPU nodes.
- Harmony note: `kgsl devfreq/{min,max}_freq` remain perf-HAL-owned
  (ROM-HARMONY); a GPU cap goes through the shared `max_pwrlevel`
  surface only.

### Efficiency digest (S6)

- New read-only `power/report.rs`: screen-on vs screen-off vs charging
  energy over the persisted one-minute buckets (energy from the
  time-weighted `avg_ua × avg_uv × dur_ms` integrals, UTC day rows,
  per-profile and top-5 per-package discharge minutes, mean/peak W and
  temperature). Exposed as `surya-prof insight report` (CLI) and the
  additive `report` insight event (`Event::Report`, protocol v4); the
  Power screen gained a "Daily digest (daemon)" card. The insight
  payload dispatch moved from `runtime.rs` into `daemon/insight.rs`
  (300-line cap).
- Device E2E: the CLI digest over real history reads 24 h
  = 10.83 Wh screen-on (2.75 W avg, 236 min) / 1.85 Wh screen-off
  (1.26 W, 88 min) / 20.07 Wh charging, peak 4.99 W at 39.2 °C, with
  Facebook (6.8 Wh) atop the per-package ranking; the app card renders
  the same numbers. 6 report unit tests anchor the energy math
  (2.2 W × 60 s = 36.67 mWh), the screen split, ranking, window filter
  and UTC day keys.

### Interaction-scoped stune boost (S3, experimental opt-in)

- New `daemon/stune_boost.rs` (default OFF via `stune_boost`): a dedicated
  250 ms worker polls the `NVT-ts` IRQ sum (the 3 s supervisor is far too
  slow to catch a scroll session) and raises
  `/dev/stune/top-app/schedtune.boost` to a small level (default 10) while
  the touchscreen is active in idle/browse use — frequency and placement
  follow the UI load instead of a floor — and releases the pack value (0)
  3 s after the last touch. One engagement attempt per touch episode.
- Harmony: the guard set mirrors the QoS release (no game/sleep profiles,
  game-mapped apps, video/camera/phone/split, thermal yields); a live
  nonzero boost is MIUI's own Dynamic Stune Boost — the worker
  **abandons** (no release write) and waits for the next episode instead
  of fighting it. The node is a cataloged pack parameter, so profile
  applies, reconcile and Service OFF already recover a crash leftover;
  no new hold file.
- State-machine semantics: the first IRQ read after start is a baseline
  (not a touch); a lost signal fails closed (immediate release); a
  blocked engagement is not retried until the next episode. 7 unit tests
  + a 3-case host E2E (`daemon_stune_boost.rs`: engage/release timing,
  game-mapped foreground never engages, default-off writes nothing).
- Device E2E: root write/readback verified (`10` → read → `0`); the
  toggle lands in Settings and the worker starts (`stune boost: worker
  started`); `adb input` correctly does NOT engage (the hardware `NVT-ts`
  IRQ needs a physical touch — the known 0.17 limitation), and no false
  writes occurred. Physical-touch engagement remains covered by the host
  E2E and the same signal class the adaptive QoS release live-verified in
  0.16/0.17.
- Config plumbing: `stune_boost` (schema-3 additive, default false) on
  both sides; the QoS/adaptive/stune flows moved to
  `DynamicProfileConfigExperimental.kt` (300-line cap) and the Settings
  screen gained the toggle row.

### Devfreq release audit (S4, negative result)

- The "stale devfreq vote" hypothesis dissolved against the device:
  `soc:qcom,cpu-cpu-llcc-bw` has its own 5-step OPP table starting at
  **4577**, so the observed `min=4577` is the stock kernel floor, not a
  leftover boost; `cpu-llcc-ddr-bw` min sits at the stock 762; the
  l3-lat mins are already daemon-managed pack keys; UFS is at its 50 MHz
  floor; kgsl min/max are at stock. MIUI's post_boot configures the
  bw_hwmon governors but writes **no min_freq** for the bw nodes. No
  release path was built (slim-build rule) — the audit and the step-table
  lesson are recorded here and in `docs/ROM-HARMONY.md` context.

### Thermal anticipation (S5 flagship, default on, Game profile only)

- New `daemon/thermal_control.rs`: while a Game-mapped app is foreground
  and the battery temperature stays ≥ 42 °C for two samples, the
  big-cluster cap is stepped down one OPP every 15 s up to two steps
  (2304000 → 2208000 → 2169600), and stepped back up every 30 s below
  40 °C until the profile cap returns. This pre-empts MIUI's thermal
  trip (which clamps hard and oscillates) with a small, reversible
  modulation — lower peak heat, no trip hysteresis, more sustained
  performance per watt.
- Mechanics: the temperature is read directly from the battery node each
  3 s tick (the 30 s env sample is too coarse); the step value is picked
  from the live OPP table only; every step re-applies the pack through
  the normal plan with a `big_cap_override` (max ≥ floor, verify,
  `written` ownership all apply), so reconciles and profile switches keep
  or drop the modulation correctly. A missing temperature signal, a
  profile switch or screen-off restores the profile cap (fail-closed).
  The floor audit only watches `scaling_min_freq`, so the modulation
  never fights it.
- Config: `thermal_anticipation` (schema-3 additive, default true) on
  both sides + a Settings row; envs `SURYAPROFILER_THERMAL_{DEBOUNCE,
  STEP,RECOVER}_MS` tune the pacing for tests. 6 unit tests + a host E2E
  (`daemon_thermal_control.rs`: step 1/2 on heat, recovery, restore, and
  a re-plan while hot keeping the modulation).
- Device E2E: game via automation → sconfig 61, caps 1804800/2304000
  intact at 35.5 °C battery with no false modulation; switch back to
  balance → sconfig 60, cap 1939200. The hot-path modulation is covered
  by the host E2E (a real hot game session remains the user's daily
  validation, as with every engine change).

## 0.17.1 — 2026-12-10 (audit hardening, kernel compatibility)

### Audit fixes (full-repo audit: engine, daemon, bridges, CLI/privacy, Kotlin, cross-cutting)

- **Numeric cap ownership (P0):** `freq_shift_is_ours` compared kHz strings
  lexicographically, so a sub-1 MHz thermal/QoS cap ("979200" >= "1708800")
  read as *ours to restore* and every apply rewrote `scaling_max_freq`
  during throttling. Caps now compare numerically; the stricter external
  cap still wins (rule 2).
- **Corrupt `state.json` + service OFF (P0):** startup used the lenient
  reader and skipped the mandated stock restore (rule 9). Startup now
  fails closed (`startup_active`, same contract as `engine_driver`).
- **Kotlin Service-OFF cancellation (P0):** `runCatching` swallowed
  `CancellationException`, flipping `enabled=true` while the CLI restore
  ran unsupervised. `runCatchingSuspend` rethrows it so
  `restore_pending` survives for the next launch.
- **Thermal release gate (P0):** the release gate ignored an owned map
  whose marker a foreign tool deleted, wedging Service OFF ON forever.
  It now counts `map_contains_owned()` like `has_holds`/`cleanup_orphan`.
- **Developer-options restore (P0):** a key captured as absent was
  restored as a fabricated `0`; both restore paths now `delete` it
  (the animation hold's contract).
- **Thermal `write_atomic` (P0):** tmp cleanup + fsync + dir sync; a
  failed install no longer litters `.surya-tmp` into the foreign-file
  scan. **Corrupt side ledger (P0):** a corrupt `display.json` etc. now
  blocks its surface from capturing (fail closed) instead of recapturing
  our own hold as the user's "original".
- P1: logcat child leak on reader-thread spawn failure; stock capture
  waits one launch boost (~45 s) and fails closed instead of recording a
  boosted floor as stock; `privacy unapply` skips the zygote restart on a
  no-op undo (new `SURYAPROFILER_NSENTER_BIN`/`_SETPROP_BIN` test knobs);
  animation/display release is live-first after a failed verify or
  restart; wake/unlock re-evaluations bypass the apply backoff and pass
  the decision-foreground override (rule 5); the Wi-Fi keeper runs its
  ~11 s IO outside the bridge mutex (`plan`/`execute`/`apply`); the
  display re-assert loop got a backoff; receiver/Tile/automation config
  IO moved off the main thread with a serial send queue.
- Dead code removed (`build_plan`/`build_plan_opt`, lenient `load_stock`,
  `Kind::FlagYN` handling stays as documented headroom, `Observe.allowed`,
  `PowerTick.interval_ms`, `set_base`'s dead return, `background_pids`
  shape → `has_background_process`, unused `ping()`, vestigial
  `kotlin-android` alias, shadowed power_supply prefixes) and doc drift
  fixed (schema-3, 92 catalog entries, freq-audit header, six missing
  host-sim env vars in the AGENTS table).

### Kernel compatibility (custom-kernel workflow)

- **Restore skips a node the kernel dropped as `locked`** (the plan's
  "node missing on this device" rule) instead of failing the whole
  restore — the stock baseline outlives kernels, and a custom build
  without the legacy `kernel.sched_*` knobs can now complete Service OFF
  (`ok=true wrote=13 failed=0` on the rebuilt 4.14.206).
- **`doctor kernel_compat` check:** inventories every cataloged node the
  deployed pack + stock baseline touch, lists the missing ones, and fails
  critically only when a core freq/governor node is absent.

### Optimizations

- `guard_path` membership is a hash set (O(1) vs an O(n²) linear scan on
  every plan key); profile floors are cached per pack mtime (the 3 s
  adaptive QoS tick no longer re-reads `profiles.json`); the four
  `persist_*_state` bodies collapsed into one generic helper; decision
  paths borrow `DaemonConfig` instead of cloning it (with its three
  BTreeMaps); the identity-lock dependency moved to std's native
  `File::try_lock` (fs2 dropped); Kotlin: `remember()` filters on the
  Apps screen, single power-watch send + per-connection battery snapshot
  on Power, charge sessions keyed on history (not the 3 s live sample),
  async app labels (binder out of composition).

### Kotlin surfacing

- `restored` per-surface flags (`saver_ok`/`input_suspend_ok`/`thermal_ok`
  and the rest of `ReleaseReport`) reach the Service-OFF report dialog
  ("all holds released" / "release failed: …"); daemon `error` events land
  in a `daemonError` StateFlow (cleared on the next applied event and on
  service stop) and render under the Service row, so a deferred
  `set_base` is no longer misreported as a failed apply.

### Contract fixtures + additive surfaces

- **Protocol golden files:** every cheap-to-construct event's serialized
  shape is checked in under `core/tests/fixtures/protocol/` — the Rust
  `protocol_fixtures` test asserts the wire shape, and a Kotlin
  `ProtocolFixtureTest` parses the SAME files (a wire change now fails
  both sides in one commit instead of drifting past the parser as a
  silent `Unknown`). Regenerate with `UPDATE_PROTOCOL_FIXTURES=1`.
- **`uid` insight reaches the app** (documented v4 surface was
  daemon-only): `INSIGHT_UID` command constant, a typed `DaemonEvent.Uid`
  parse branch, a `uidInsight` StateFlow and a Diagnostics card
  (per-UID residency rows with package names for shared UIDs).
- **`check.sh` gained `:app:lintDebug`** (AGP built-in lint; errors fail,
  warnings are informational — currently 0 errors).
- `zip` bumped 0.6 → 2.6 (privacy repack only; `FileOptions<'_, ()>`).

## 0.17.0 — 2026-12-06 (adaptive QoS release, PSI, per-UID insight, trace)

### Adaptive stale QoS release

- **New opt-in `qos_release_adaptive`** (default OFF; Settings → Advanced,
  under the existing `qos_release` toggle). With both on, the daemon writes
  `msm_performance.cpu_min_freq=0` when:
  - the touchscreen has been quiet for **3 s** (`NVT-ts` IRQ sum from
    `/proc/interrupts`, read-only), and
  - PSI CPU `some avg10` is **< 5 %** (`/proc/pressure/cpu`), and
  - the existing screen/profile/scenario guards pass.
  A recent touch or a contended CPU keeps MIUI's boost; the floor value may
  change freely (touch, not value age, is the adaptive gate).
- **Load guard:** with both adaptive signals live, the lagging 1-minute
  `load1` guard is skipped; the safe mode and the adaptive fallback (missing
  touch/PSI) keep `load1 < 1.5`.
- The safe 60 s mode remains the default. The five-minute summary names the
  mode (`adaptive 3 s quiet`). Toggle/restore resets the touch window too.
- Only `cpu_min_freq` is written; `cpu_max_freq`, `sched_boost`, `cpu_boost`
  and thermal remain untouched.

### PSI telemetry

- `EnvSnapshot.psi_cpu_some` (read-only) from `/proc/pressure/cpu`; absent
  without `CONFIG_PSI`.

### Per-UID frequency residency

- **`surya-prof insight uid`** parses `/proc/uid_time_in_state` (little +
  big clusters), maps UIDs through `cmd package list packages -U`, and
  returns the top 30 UIDs with their per-frequency mix and top frequency.
  Read-only, on demand; the shared-UID package label is one of its packages.

### Trace diagnostic

- **`surya-prof trace qos --seconds N`** creates an isolated
  `instances/surya-qos-<pid>` tracefs session, enables
  `power:cpu_frequency_limits` (+ `cpu_frequency`), snapshots `trace`, and
  attributes each floor write to its PID/comm (resolving tracefs `<...>`
  through `/proc/<pid>/comm`). It reports writers, the high/low timeline and
  transitions, then removes the instance. No kprobes/function tracer/debugfs
  are required; nothing outside the instance is written.

### Verification

- **371 Rust unit tests** (adaptive state, touch/PSI parsers, UID residency,
  trace parser, proptest fuzzers), **30 daemon E2E**, **66 Kotlin JVM**;
  fmt/clippy/architecture/asset lockstep clean.
- **Device E2E 2026-12-06** (surya, MIUI 14, custom 4.14.206, launcher):
  - 7-minute idle sample: floor low **100 %** (210/210); `time_in_state`
    delta policy0 **88.1 %** at 576 MHz (1.1 % at 1248, 5.4 % at 1708),
    policy6 **98.8 %** at 652 MHz (0.1 % at 979, 0.4 % at 1939). The
    five-minute summaries were 96 % then 100 % low, with
    `adaptive 3 s quiet` in the line.
  - 16-thread `yes` contention: PSI `some avg10` rose to **38.3 %** and the
    floor stayed high; after the threads stopped and PSI fell below 5, the
    daemon released at 18:30:10 with `load1` still **2.23** (the adaptive
    path skips it).
  - `trace qos` captured the **root QTI perf HAL**
    `perf@2.2-servic` (PID 1081, 8 events: launch 1804/2304 and re-apply
    1248/979) and the daemon `surya-prof` (PID 22303, 4 events: releases to
    576/652), high 4286 ms / low 3436 ms / 8 transitions. This is the
    definitive writer attribution the kprobe-less kernel could not give.
  - `insight uid` returned the top UIDs (system 1000, root 0, Facebook,
    WhatsApp, Maps, DevCheck, GMS, ...) with the little/big split; DevCheck
    at 10156 was 35.1 % at 576 MHz.
  - No reboot; service left ON with `qos_release=true`,
    `qos_release_adaptive=true`.

## 0.16.0 — 2026-12-06 (QoS release reliability + duty-cycle telemetry)

### Stale QoS release hardening

- **A read-back race is no longer a failed release.** When the write to
  `msm_performance.cpu_min_freq` is accepted but the perf HAL re-applies its
  floor before the read-back, the daemon used to arm the five-minute
  backoff. It now retries after the normal grace; the five-minute backoff is
  reserved for a real write error (`EINVAL`/`EPERM`).
- **Five-minute duty-cycle summary.** With `qos_release` enabled the daemon
  logs e.g. `qos release: floor low 52% of 21 samples (2 writes, 60 s
  grace)`. Only allowed samples count (screen on, idle/browse/locked, low
  load, no Game/video/camera/phone/split), so a deliberate boost episode
  cannot dilute the number.
- **Consistent floor-audit log.** When the release is enabled the audit says
  `qos_release will clear it` instead of `not fighting it`.
- **Grace stays 60 s.** The opt-in, default-off mode is unchanged; the
  aggressive 3 s re-release and the idle max cap remain candidates informed
  by this telemetry.

### Verification

- **347 Rust unit tests** (3 new: read-back race, duty-cycle window, reset),
  **29 daemon E2E** (the QoS E2E now re-applies the same MIUI hint and
  asserts a second release), **66 Kotlin JVM tests**; fmt/clippy/
  architecture/asset lockstep clean.
- **Device E2E 2026-12-06** (surya, MIUI 14, custom 4.14.206, launcher,
  DevCheck force-stopped): 210 × 2 s samples over 7.0 min → floor low
  **87.6%**, high **12.4%** (one 60 s episode at 1248/979). The first
  five-minute summary logged `floor low 52% of 21 samples (2 writes, 60 s
  grace)` (includes the grace); the next logged `floor low 100% of 20
  samples (0 writes, 60 s grace)`.
- **Residency delta:** policy0 74.4% at 576 MHz, 13.8% at 1248 MHz, 5.9% at
  1708 MHz; policy6 84.9% at 652 MHz, 13.5% at 979 MHz, 0.7% at 1939 MHz.
  The instantaneous `scaling_cur_freq` is sampling-biased (the adb `cat`
  itself wakes the little cluster); `time_in_state` is the reliable metric.
  No reboot; service left ON.

## 0.15.0 — 2026-12-05 (opt-in stale QoS release)

### Stale MIUI floor release

- **Opt-in and default OFF.** New `qos_release` config + Settings → Advanced
  toggle. The daemon releases a stale `msm_performance.cpu_min_freq` hold to
  zero after 60 s of an unchanged high value. This is the *only*
  `msm_performance` write in the project; `cpu_max_freq`, `sched_boost`,
  `cpu_boost` and thermal are never touched.
- **Guards:** screen on; active profile Power Save/Balance (not Game/Sleep);
  idle/browse/locked scenario only; no Game-mapped foreground, video,
  short-form, navigation, split/float, camera/phone/ARVR or MIUI performance
  mode; `load1 < 1.5`. A failed write backs off 5 min; a new boost value
  restarts the 60 s grace.
- **Kernel evidence:** `msm_performance.c`'s `perf_adjust_notify()` is a soft
  `cpufreq_verify_within_limits()` notifier. The manual probe showed a write
  to zero drops `scaling_min_freq` immediately, while `sched_boost=1` does
  not hold it. The driver rejects a trailing space (`EINVAL`); the writer
  sends exactly `0:0 … 7:0` with no trailing space.
- **Device E2E:** real app with `qos_release=true` logged
  `qos release: stale MIUI floor 1248000/1248000 kHz -> 0 (profile balance)`.
  `scaling_min_freq` fell to 576000/652800; MIUI re-applied the floor later
  and the daemon released it again after the grace. Service remained ON; no
  reboot.

### Verification

- **344 Rust unit tests, 29 daemon E2E, 66 Kotlin JVM tests**; fmt/clippy/
  architecture/asset lockstep clean.
- Device state after verification: app 0.15.0 / versionCode 15, service ON,
  `qos_release=true`, active Balance, `cpu_min_freq=0`,
  `scaling_min_freq=576000/652800`, `sched_boost` and `cpu_max_freq` not
  written by the project.

## 0.14.0 — 2026-12-05 (per-profile CPU floors + wake audit)

### CPU floor lifecycle

- **Every profile owns both per-policy floors.** The pack parser rejects a
  `policyN.scaling_max_freq` without its `policyN.scaling_min_freq`; the
  shipped floors stay at the device's lowest *used* OPP (576000 little /
  652800 big). The kernel advertises a 300000 OPP on this build but has never
  selected it, so 0.14.0 does not hardcode or write it.
- **Masked floor staging.** MIUI's `msm_performance` QoS raises the live
  `scaling_min_freq` during a wake/launch boost. `FreqMin` now writes the
  profile floor once underneath that QoS (the kernel keeps the requested
  policy min and exposes it when the boost releases), then stops rewriting;
  without this a routine plan accepted the boost as “external wins” and the
  lower floor was never installed.
- **Floor-clamped cap restore.** An MIUI boost also clamps
  `scaling_max_freq` up to the live floor. A cap that rose above the engine's
  last verified write is now restored to the profile value; a cap below that
  write remains thermal/QoS and still wins. This fixes the little cluster
  staying at 1612800 after waking from Sleep instead of Balance's 1708800.
- **Governor matrix.** Power Save and Sleep use `powersave` at the floor;
  Balance uses `schedutil`; Game uses `performance` pinned at the full caps
  (the Game thermal config still caps the policy max). Balance's hidden
  little-cluster colocation floor drops from 1248000 to the stock 740000.
- **Screen-on release audit.** The floor audit still never fights an active
  MIUI QoS. Once `msm_performance.cpu_min_freq` is zero (floorless), a stale
  higher `scaling_min_freq` is repaired through a forced reconcile after the
  grace, instead of waiting for a 30-minute watchdog.
- **Wake is immediate.** `screen on` and `user_present` now re-evaluate at
  once. A wake no longer waits up to 12 s in the Sleep profile when the
  foreground package did not change (for example, our own UI on the lock
  screen).

### Diagnostics / insight

- `diag` carries the active profile's requested floors, the live MIUI
  `msm_performance` floor and the lowest advertised OPP; Diagnostics shows
  “MIUI is holding the CPU floor” when applicable.
- New on-demand `insight cpufreq` reads `policy{0,6}/stats/time_in_state`
  and reports per-frequency residency plus the share at the live floor.
  Diagnostics gains a “CPU frequency residency” card. Read-only, no timer,
  no new dependency.

### Verification

- **338 Rust unit tests, 28 daemon E2E, 66 Kotlin JVM tests**; fmt/clippy/
  architecture/asset lockstep clean.
- Device (surya, MIUI 14, custom 4.14.206 kernel, no reboot): Balance
  1708800/1939200 with the floor staged under MIUI's 1612800/1843200 QoS;
  screen-off Sleep `powersave` 576/652 + `sconfig=63`; wake while locked
  re-applied Balance in under 3 s; Power Save → Balance raised
  1612800/1843200 → 1708800/1939200; Game `performance` 1804800/2304000;
  Service OFF restore 18/18, `sconfig=0`, `active=null`, stock caps.

## 0.13.0 — 2026-12-05 (battery insight + care + audit hardening)

### Audit hardening (2026-12-05)

- **Engine frequency caps.** `State.written` now records every verified
  engine write. A cap/floor the engine itself set can be raised/lowered by a
  profile switch; a stricter live cap from thermal/perf-HAL is still
  respected. Device-verified: Power Save → Game now writes
  1804800/2304000, sleep → balance raises the caps again.
- **Stale stock keys** are filtered from the reconcile profile (catalog +
  guard) instead of voiding every plan; a corrupt legacy `snapshot.json` no
  longer blocks a valid `stock.json`. The first stock capture waits (bounded)
  for MIUI's interaction-scoped wake/launch floor to decay, so a boosted
  `scaling_min_freq` is not stored as “stock”.
- **Render scale** now checks `/data/system/packages.list` and refuses a
  package whose uid is not a user app (the name-only denylist is still a
  second guard); an unreadable list keeps the old behaviour on host/sim.
- **Apply failures** carry an optional `error` line (first plan error,
  rejected key or lock reason) in the `applied` event; the app shows it in
  the apply report and the failure notification instead of only a count. A
  persistent apply failure now backs off (15 s → 5 min) and a failed sleep
  apply retries on the supervisor tick instead of waiting 30 min.
- **Plan safety:** `min ≤ max` after OPP rounding, a floor that appears after
  planning gets the 3.5 s retry, an all-locked real-device plan is not marked
  active, and `--profiles FILE` now feeds the stock union.
- **Privacy manual apply** re-checks the pinned build, live stock hash,
  patched hash and SELinux label before mounting; partial mounts roll back,
  the UI refuses Apply/Reboot on an unsupported build, and `status` verifies
  the patched copy.
- **Bridge write-ahead:** display/downscale/animation/affinity captures are
  persisted before their first device write; downscale keeps the prior on a
  read-back failure; release refuses to overwrite a newer user/MIUI value.
- **Service OFF recovery:** a successful restore can be re-enabled
  (`restored_complete`), the notification/tile STOP honours a fresh START,
  and the daemon decodes a corrupt `state.json` as “restore needed”.
- **Screen/lock:** `user_present` forces screen-on (a missed
  `ACTION_SCREEN_ON` can no longer pin sleep), split probes clear a stale
  multi-window after 3 failures, and `set_base` is deferred while the panel
  is off or split.
- **Time:** drain alerts, sleep grace, hibernation and power elapsed time use
  wall/boot time; a suspend gap no longer looks like a few awake seconds.
- **Saver/dev-options:** verified saver restore, strict `settings get`
  captures (a read failure cannot become a fabricated 0), and an orphan
  input-suspend release on the CLI `clean` path.
- **Thermal:** a canonical foreign `thermal-map.conf` is detected by content,
  not filename; release can remove it with our marker; select/reinstall
  failures retry with backoff; an unreadable `sconfig` fails closed.
- **Stability:** single-writer CLI guard held for the operation, bounded
  stderr writer, non-blocking `diag` holds cache, hibernation cancellation and
  foreground check, apply backoff, startup stock restore when disabled, and
  a bounded `surya-prof log`/CLI writer that survives EPIPE.
- **App:** deploy retry on resume, in-flight daemon/client cancellation,
  MY_PACKAGE_REPLACED boot path, `daemonConnected` in the service row,
  app-list reload, config corruption quarantine, clear-log persistence and
  the locked-apply report no longer says “everything in sync”.
- **Verification:** 329 Rust unit tests, 26 daemon E2E, 64 Kotlin JVM tests;
  fmt/clippy/architecture/asset lockstep clean. Device: frequency-cap raise
  and Service OFF restore verified on 2026-12-05 (no reboot).

- **Read-only battery/heat insight (`engine/insight/` + `daemon/insight.rs`).**
  On-demand `insight` command with four kinds: kernel wake sources
  (`/sys/class/wakeup`, `mark` baseline, boot-id gated), top battery use
  (`dumpsys batterystats --charged`, `Estimated power use` + partial wake-lock
  fallback), CPU use now (2 s `/proc/<pid>/{stat,status}` sample, uid→package
  map) and battery health (`dumpsys battery`). Jobs run on short-lived threads
  and never block the 3 s decision loop; no node/setting is written. Also
  exposed as `surya-prof insight <kind> [--mark]` for device R&D.
- **Threshold alerts (`daemon/alerts.rs`).** Temperature warning (default
  45 °C, clears 3 °C below) and screen-off drain report (30 min+, not
  charging; notification at ≥1 h, ≥2% lost and the configured %/h). The daemon
  emits `alert`; the app owns the notification channel.
- **Battery care holds.** Opt-in animation-scale hold (`Settings.Global`
  window/transition/animator, captured in `animation.json`, restored on
  Off/Service OFF/exit), selected-app hibernation after screen-off
  (`am kill` background-only or `am force-stop`, protected/foreground/charging
  skipped) and a screen-off Wi-Fi keeper that only re-enables a Wi-Fi that was
  on at screen-off; airplane mode is respected and a Wi-Fi already off at
  screen-off stays off (a later user off is documented as indistinguishable).
- **Protocol v4 (additive).** `insight {kind, mark?}`; events `wakeups`,
  `top_drain`, `cpu_now`, `battery`, `alert`; `restored.animation_ok`.
  Config schema 3 adds the battery-care keys; schema-2 files still load.
- **UI.** Diagnostics gains wake sources / top battery use / CPU now /
  battery health / recent alerts cards and Mark/refresh actions; Power gains
  the battery-health card; Settings gains Battery care (warnings, animation)
  and Hibernate/Wi-Fi-keep cards with the launchable-app picker.
- **R&D / attribution.** Ideas adapted clean-room from HyperCool
  (GPL-3.0-or-later, no code copied); see `docs/BATTERY-INSIGHT.md` for the
  compatibility matrix and the deliberately rejected surfaces (charge pause,
  heat guard, refresh rate, cpuidle/UFS, RAM/zram). Host: **329 Rust unit
  tests**, **26 daemon E2E**, **64 Kotlin JVM tests**; fmt/clippy/
  architecture/asset lockstep clean. Device E2E is still required.

## Unreleased — 0.12.0 candidate (scenario observer + privacy system mod)

- **Read-only scenario observer (`daemon/observer/`).** Labels every power
  sample and one-minute bucket with the usage scenario: sleep, lock, split,
  float (MIUI floating/PiP-like window), game, video, short-form, nav,
  browse, idle. Sources: media sessions (`state=3` + the "Audio playback"
  uid section), `dumpsys window` `mode=pinned`, MIUI's own `sconfig` choice
  (21 video / 19 navigation / game-family 9/10/13/16/20/23), screen+lock
  state, split state and package tables. Priority: lock > split > float >
  game > MIUI scenario > attributed playback > package table > idle.
- **Floor regime marker** (diagnostics): `floorless` (screen-off release or
  adb-driven), `pin` (idle screen-on), `boost` (MIUI wake/launch boost) —
  derived from `msm_performance.cpu_min_freq`; the observer never fights the
  floor (hard rule 1).
- **Power usage per scenario.** Additive proto v3 `scenario` field on
  samples/buckets (legacy JSONL rows parse as `None`); duration-dominant
  aggregation with the same unknown-wins rule as pkg/profile; screen-off
  buckets always carry `sleep`. The Power screen gains a "By scenario"
  card; `diag` exposes the live scenario + regime; the `state` event carries
  the scenario label.
- Ownership untouched: no new writes, no scenario taken from MIUI.
- Host: **291 Rust unit tests** (+10 privacy/dev-options), 21 daemon E2E
  (incl. a scenario-transition E2E), Kotlin JVM tests for scenario
  aggregation/merge/labels + additive parsing; fmt/clippy/architecture/asset
  lockstep clean.
- **Privacy system mod (`surya-prof privacy` + Settings card).** On-device
  in-place DEX patcher for `WindowState.isSecureLocked()` and MIUI's
  `WindowStateAnimatorImpl.isAllowedDisableScreenshot()`; hash-gated to
  `V14.0.2.0.SJGIDXM`; patched copies live in `/data` and a boot script bind
  mounts them over the stock jars (no module, no `/system` write). Soft
  `privacy apply|unapply` uses `nsenter` + `ctl.restart zygote`; a 3-strike
  boot counter and `disable` sentinel fail closed. Settings gains a
  `Privacy & anti-detection` card, a multi-select app picker, and a
  write-ahead developer-options hold (`development_settings_enabled`,
  `adb_enabled`, `adb_wifi_enabled`, per-app, `am_proc_start` pre-arm,
  restored on leave/lock/screen-off/Service OFF/crash). `adb` drops while a
  selected app is in front by design. Device evidence: `docs/PRIVACY.md` and
  `docs/HISTORY.md` → `PRIVACY-2026-11-27.md`.
- Privacy host: DEX/jar/boot-script fixtures, real-jar opt-in test, and the
  dev-options gate/state tests.
- Device evidence: `docs/HISTORY.md` → `SCENARIO-OBSERVER-2026-11-26.md`.

## 0.11.0 — 2026-11-26 (Power usage + Phase 0 safety/telemetry integrity)

- Startup foreground peek keeps mapped apps active across daemon restarts;
  peek sequencing prevents older wake/unlock results from winning.
- Periodic foreground fallback repairs a hung or cleared logcat stream.
- Lock screen returns to the universal base instead of retaining a Game
  mapping; bridge saver attribution is updated before slow thermal work.
- Forced reconciliation preserves stricter external thermal caps.
- Decoded MIUI offset scenarios (`112`, `108`, `117`, `118`, …) survive thermal
  release/cleanup and are no longer replaced with stock normal.
- Unowned `input_suspend=1` is released before a new R&D hold can capture it;
  hold persistence is fail-closed and atomically fsynced.
- PID-file create/unlink race replaced by an OS-backed `flock` on
  `daemon.lock`; concurrent startups have exactly one winner.
- Power sampling uses actual elapsed time, wakes on screen changes, joins
  before final flush, merges same-minute partials without data loss, dedupes
  segment replays, reconciles peaks, and makes Clear fail-closed. Legacy
  duplicate-minute files are healed on load; a zero-duration first reading
  contributes extrema/peaks without fabricating represented time.
- Power protocol adds backward-compatible segment bounds/energy/ID; the app
  resubscribes after daemon reconnect and rejects malformed snapshots.

- **Power usage screen (read-only).** Home → Power shows live battery-side
  current, watt, voltage, temperature, charger input (when the kernel exposes
  a rail), battery health and warnings for `input_suspend=1`,
  `battery_charging_enabled=0`, or a status/current mismatch. No charge
  control is added; the fast sampler never writes a sysfs/proc node.
- **Daemon-owned history.** A dedicated sampler reads battery/charger sysfs
  every **3 s screen-on / 30 s screen-off** and aggregates **one-minute
  buckets** into append-only `power-history.jsonl` (7-day retention,
  all-time `power-peaks.json`). A clean exit closes the in-progress bucket;
  SIGKILL loses at most one minute. Clear deletes both files and resets the
  in-memory ring.
- **Attribution.** Buckets carry the active Device Profile (including Sleep)
  and the last real foreground package only while the screen is on and
  unlocked. The app derives time-weighted per-profile and per-app averages
  (apps need 2+ minutes), charge sessions (added mAh, duration, peak) and the
  all-time peak tiles.
- **Protocol (v3, additive).** `power {watch, window_s?}`, `power_clear`;
  events `power` (snapshot: `window_s`, `live`, `current_bucket`, `history`,
  `peaks`) and `power_live` (`sample`, in-progress `bucket`). Window clamped
  10 min–7 d; `power` replies use the reliable path.
- **UI.** Live card, charge-session card, signed power chart (1h/6h/24h,
  positive = usage / negative = charging, screen-off strip), peak record,
  by-profile and by-app lists, clear confirmation, and a service-off CTA.
  Formatting/aggregation lives in pure Kotlin (`PowerFormat`/`PowerAggregate`)
  with JVM tests.
- **Internal split.** `daemon/proto.rs`'s stdout `Publisher` moved to
  `daemon/publisher.rs` and the PID guard to `daemon/instance.rs` to keep the
  file budget (no behaviour change).
- Host: **264 Rust unit tests**, **21 daemon E2E** and **54 Kotlin JVM
  tests** pass; fmt, clippy, architecture guardrails and APK build are clean.
  Coverage includes startup/peek sequencing, thermal offset ownership,
  write-ahead hold persistence, the single-writer lock, elapsed-time power
  aggregation, legacy history healing, segment replay deduplication,
  reconnect/resubscribe and fail-closed Clear.
- Device E2E (surya, 2026-11-26): live 797 mA / 3.51 W at 85% matched sysfs
  (`current_now=-798645 µA`, `voltage_now=4403272 µV`); `usb (USB_CDP)`
  reported via `uevent`; `input_suspend=1` showed the bypass warning and
  restored to 0; screen-off Sleep bucket (2 samples/60 s), per-app/profile
  rows, peaks, Clear (files deleted, live continues), history survived
  Service OFF/ON, and the full 19/19 stock restore kept the Power CTA while
  off. Phase 0 final build (`b14e4fe1…` / APK `6db01e77…`) additionally
  verified legacy history healing (70 rows → 67 minutes), Power reconnect
  after SIGKILL, crash-hold recovery, camera yield and preservation of MIUI
  `sconfig=12` through Service OFF, all holds released and `doctor ok:true`.
  Evidence: `docs/HISTORY.md`.

## 0.10.0 — 2026-11-24 (per-app render scale + optional display scale)

- **Per-app render scale (opt-in, default OFF).** Uses the Android 12
  GameManagerService shell interface (`cmd game downscale <ratio> <pkg>`)
  through `bridge/downscale/`: the app renders into a uniformly smaller
  buffer while its dp layout, aspect ratio and density stay unchanged (only
  DPR shrinks; verified with Chrome: `inner=432x815`, DPR 2.5→1.25 at 0.5,
  `mCompatFrame=540x1200`, `mGlobalScale=2.0`). Captures the prior
  PlatformCompat override from `dumpsys platform_compat` and restores it on
  unmap/Service OFF/exit (`downscale.json`, `downscale_ok`). Persistent while
  Service ON so apps start already scaled (a live change can relaunch
  Chrome); a foreground re-check re-asserts MIUI Game Turbo drift.
- **Optional global display scale (default OFF).** `bridge/display/` sets
  exact 20:9 `wm size` + density presets (80/75/70/HD 720p standard/HD
  compact/60/50), captures the user's exact size/density overrides (this
  device: no size override, density 400), and restores them on Off/Service
  OFF/exit (`display.json`, `display_ok`). `hd` = 720x1600 @320 (vendor 720p
  density, larger/readable UI), `hd-compact` = 720x1600 @267 (same 431dp
  layout as native 400/1080).
- **R&D evidence (60 s samples, brightness 400, 60Hz, input_suspend):**
  Chrome WebGL stress 2209.6→1564.0 mW (−29%) with native+0.65, and
  2209.6→1309.8 mW (−41%) with 720p+0.8; Seven Knights
  2781.1→2039.3 mW (−27%, native+0.8) and 2781.1→1789.3 mW (−36%, 720p).
  TikTok was neutral (1911.8→1912.8 mW; GPU ~8%→4.4%): video decode/network/
  panel dominate, so render scale is not a doomscrolling power fix. Density
  is a UI-scale knob, not a performance knob (720p buffer is 720x1600 at any
  density).
- **UI:** Apps Profile bottom sheet gains “Render scale” (Off/90/80/75/70/
  65/60/55/50) with the effective buffer size and app-row badge; Settings
  gains “Display scale (system-wide)” with the exact presets and a warning.
- **Config:** schema-2 additive `app_downscale` map and `display_scale`
  string; `downscale_ok`/`display_ok` in `restored`; diag holds expose
  downscale/display state.
- Host: unit tests (ratio canonicalization, PlatformCompat parser, 20:9
  presets, wm parser) + 2 daemon E2E (downscale capture/apply/restore with
  prior 0.8; display apply/Off exact density restore).
- Device E2E (surya, 2026-11-24): Seven Knights with per-app 0.8 reports
  `mCompatFrame=864x1920` / `mGlobalScale=1.25` while `mFrame` stays
  `1080x2400`; display `hd` sets `wm size 720x1600` + density 320 and the
  combo reports `mFrame=720x1600` / `mCompatFrame=576x1280`; force-stop exit
  restores `wm` 1080x2400 @400, `cmd game downscale disable`, empty state
  files and `downscale_ok/display_ok=true`.

## 0.9.0 — 2026-11-24 (opt-in thread placement + reference hardening)

- **Thread placement (Fase 6, default OFF).** While an app mapped to
  **Game** is in front, the daemon pins the critical render-path threads to
  the gold cores and restores the captured affinity when the app leaves, the
  screen turns off, the phone locks, or the service stops:
  `UnityMain`/`GameThread` -> cpu6–7 (`c0`), `UnityGfx*`/`RenderThread`/
  `RHIThread` -> cpu6 (`40`); worker/audio threads are left alone. Threads
  are matched by kernel `comm`, the target must be the package's own main
  process (uid >= 10000), and a mask is only written when it is a subset of
  the thread's live `Cpus_allowed_list` (never widen). Per-tid restore points
  live in `affinity.json`; a SIGKILL is repaired at the next daemon start.
  New Settings switch, config key `thread_affinity` (schema 2, additive),
  `restored.affinity_ok`, and a Diagnostics row. Host E2E fakes `/proc` +
  `taskset`; device E2E below.
- **Thermal repair after a failed select.** A corrupted owned config (marker
  survived, bytes did not) now triggers one `install_all()` rewrite before
  the normal backoff; `mi_thermald` reloads through its config-dir inotify.
- **Doctor: config-path corruption + UFS health.** A
  `/data/vendor/thermal/config` that became a file is reported
  (`config_is_dir=false`) and `--fix-thermal` rebuilds it (`chattr -i` →
  remove → mkdir). `diag`/`doctor` gain read-only UFS health
  (`life_time_estimation_a`, `eol_info`); Diagnostics shows the decoded
  values.
- **Docs corrected.** The thermal README no longer claims MIUI's
  `VIRTUAL-SENSOR` is unusable: vendor defines it as a weight-1 alias of
  `nvm-therm-adc`, which our configs address directly. `mi-thermal-crypt`
  has no explicit license file; our implementation is independent and
  verified with differential vectors.
- Host: Rust unit tests + 2 new daemon E2E (placement on/off, restore on
  leave + Service OFF); Kotlin config/diag tests extended.
- Device E2E (surya, 2026-11-24): Seven Knights mapped to Game → `sconfig=61`
  and `RenderThread`/`UnityGfxDeviceW` pinned to cpu6 (`UnityMain` was
  already on 6-7 without our write); leave → 4/4 released, `affinity.json`
  empty, `sconfig=60`; daemon exit (force-stop) → `affinity_ok=true`, same
  restore. Corrupt `thermal-game.conf` → select failure logged, configs
  reinstalled, game loaded on the retry. Doctor `storage_health` =
  `0x06`/`0x01`, overall `ok=true`.

## 0.8.0 — 2026-11-24 (freq floor audit + observability)

- **Freq floor audit sentinel (default ON, screen-off scope).** Reports of
  an idle CPU pinned at a high frequency traced back to
  `scaling_min_freq`: the profiles write the floor low, so a high floor
  means an external writer. Device measurement (2026-11-24) settled the
  model: MIUI's screen-on floor is a bounded overlay (wake ~10 s, app
  launch ~40 s) that releases on its own — fighting it on screen would
  cut legitimate boosts. So the audit acts only while the screen is
  OFF (no interaction is possible there): a floor above the active
  sleep profile for >30 s is logged with full context and re-asserted
  through the normal forced apply (closing the real gap: in-place
  applies skip drift and the watchdog only runs every 30 min). Yields
  to MIUI performance mode; a non-sticking re-assert backs off
  (30 s→300 s cap) and reports "external floor holder suspected".
  Screen-on drift is logged once per episode, never fought. Heals flow
  into the auto-revive stats.
- **Levelled logging infra** (`core/src/logging.rs`): ring buffer (512
  lines) + rotating file sink (`<state_dir>/logs/daemon.log`, 512 KB,
  one generation) + stderr mirror for the app's logcat relay. Levels via
  `SURYAPROFILER_LOG` and the config `log_level` (applied live on
  reload); components tag every line (`daemon`, `apply`, `floor`, ...).
  New diagnostics: worker per-key failures (`apply` at debug/warn).
- **`diag` gains `recent_logs`** (~120 newest lines) — the app seeds its
  Diagnostics log view from the durable ring. Settings gains a
  "Freq floor audit" switch (ConfigCodec schema-2 additive keys:
  `freq_floor_audit`, `log_level`).
- **CLI:** `surya-prof log [--last N] [--level L] [--follow]` (durable
  log tail) and `surya-prof debug env` (read-only live freq/thermal
  report: live vs profile floors, stock values, governors, thermal
  mode — the one-shot "why is my CPU frequency high" answer).
- Sampler: `EnvSnapshot` gains `little/big_min_mhz` (the floor was
  invisible before) and the active governors.
- Host tests: floor-audit E2E (sleep drift → heal → stats; screen-on
  drift noted, never fought), logging rotation/filtering, freq-audit
  state machine unit tests, `recent_logs` in diag.
- Device E2E (surya): injected a stuck sleep floor (1017600/979200) —
  healed in ~40 s with the full log story; `log`/`debug env` verified
  on device; force-stop → stock restore (36 keys, 0 failed).
  Evidence: `docs/HISTORY.md` (2026-11-24).

## 0.7.2 — 2026-11-24 (REA ownership map)

- Reverse-engineered the shipped MIUI/QTI components with REA (Ghidra for
  ELF, JADX for APK): `mi_thermald` (inotify on `sconfig` + the config
  dir, data-dir shadowing, map IDs < 65), `com.miui.powerkeeper`
  (ID space 0–24, offsets +30/+100/+200, performance-mode chain,
  per-game −2 °C virtual-sensor compensation list), `perfservice`
  (pure binder proxy), `power-hal` (reads `/vendor/etc/powerhint.xml`).
- Decoded the `perfboostsconfig.xml` hint inventory (sdmmagpie) and
  classified **26 catalog nodes as SHARED** with the perf HAL;
  `/dev/cpuctl` added to the forbidden guard.
- `thermal_scenario`: base 0–24, REA-confirmed offsets, `is_miui_sp_game`;
  diag gains `miui_sp_game` and the Thermal card explains the compensation.
- `docs/ROM-HARMONY.md` — the node-ownership map. E2E with a real game
  (Seven Knights): `sconfig=61`, no MIUI override, base re-assert, stock
  restore.

## 0.7.1 — 2026-11-23 (reference-repo audit)

- Forbidden guard +5 (live-verified): `sched_boost_top_app`,
  `sched_prefer_sync_wakee_to_waker`, UFS
  `1d84000.ufshc/{clkscale,clkgate,hibern8}_enable`.
- `crypt.rs`: differential vectors against the reference
  `mi-thermal-crypt` binary; `is_encrypted` + `decrypt_or_plain`
  (plaintext vendor maps tolerated).
- `doctor --fix-thermal`: foreign-file scanner/repair in
  `/data/vendor/thermal/config` (classification, module ships,
  `chattr -R -i` → remove → `restorecon -DFR`); CLI-only, daemon stopped.


## 0.7.0 — 2026-11-22 (SoC value optimization)

- **Game is now efficiency-first.** Measured on the Epic Seven title screen
  (60 fps, GPU-bound): the old aggressive CPU/sched/VM/cpuset profile spent
  **+2.6 % power for no fps gain** and made a CPU/GPU canvas stress page worse
  (p95 33 ms vs 17 ms). The new Game keeps full CPU/GPU caps, game touch boost
  (`input_boost_freq=0:1804800`), `top-app.prefer_idle` and the deadline I/O
  values, with stock CPU/sched/VM/cpuset values. Result: **−1.8 % power vs
  stock** at identical 60 fps, and the stress-page regression is gone.
- **Balance verified better than stock.** Chrome scroll, paired 3-minute
  runs: **−4.4 % power** at identical 60 fps and p95 (17.0 ms), because the
  profile caps CPU/GPU without touching frame pacing.
- **Game thermal headroom raised** (user-approved, kernel-limited):
  SS-CPU6 56/60 → 58/62 °C, SS-CPU0 58 → 60 °C, GPU 58/62 → 60/64 °C,
  CCC 61 → 63 °C. `MONITOR-BAT`, `MONITOR-BCL`, `MONITOR-TEMP_STATE` and LCD
  remain; kernel LMH/BCL is still the hard limiter.
- **R&D:** added a SurfaceFlinger frame-timing harness (real p50/p95/p99/jank
  for Chrome and GL game surfaces), a 3–5 minute A/B/B/A runner, and an
  SoC-node write/readback audit. Bus-DCVS/cgroup/sched/popp nodes are
  writable but produced no measurable win on this build, so they stay
  documented and uncataloged (slim-build rule).
- **Version:** crate/app 0.7.0 (versionCode 9).

## 0.6.0 — 2026-11-22 (correctness + guardrails)

- **Engine:** `core_ctl.min_cpus` now clamps against the `max_cpus` the same
  plan writes (sleep→wake no longer under-applies 2/6); caps locked by a
  transient MIUI boost are retried once after decay; `guard_path` rejects
  every non-catalog path (lexically normalized); `verify` fails on plan
  errors/all-locked; `restore` converges internally, skips stale stock keys,
  and fails closed on a corrupt baseline.
- **Daemon:** the worker owns exit cleanup and is joined before the daemon
  exits (no restore/apply race); stderr writes cannot abort the exit path;
  worker PID lock is create-new + cmdline-checked; CLI `apply` refuses to run
  beside the daemon; config parse/schema failures fail closed; bridge syncs
  are gated by `enabled`; stale peeks are ignored; terminal replies are not
  dropped by stdout backpressure.
- **Bridge/thermal:** saver/input holds re-assert on live drift and persist
  their restore point before writing; release is read-back verified; thermal
  follows the applied profile (not the decision), re-reads `sconfig` for
  MIUI preemption, yields before backoff, and treats 17/18 as camera
  scenarios; orphan `input_suspend=1` is released at startup.
- **App:** single-flight daemon start with a `hello` gate, synchronous
  restart stop, OFF→ON generation guard, late-event generation guard,
  Result-based config writes (fail closed, no silent overwrite), full
  diagnostics share, runtime labels in the notification, lazy app icons,
  and ~390 unused imports removed.
- **Guardrails:** `arch-check` fails oversized files and checks Kotlin
  protocol/config purity + protocol version parity; `check-assets` enforces
  binary version/lockstep; CI runs arch-check and the asset check; build.sh
  verifies assets; deploy doctor uses the app config path.
- **Device E2E (2026-11-22):** sleep→wake core_ctl 6/6, full Service OFF UI
  restore 18/18 (sconfig 0), force-stop restore, CLI single-writer gate,
  doctor deployed pack + stock baseline. Reboot remains from the 2026-11-21
  pass.
- **Version:** crate/app 0.6.0 (versionCode 8).

## Unreleased — modularization (2026-11-20)

- **Service OFF is gated on every hold.** A failed MIUI saver, input-suspend
  or thermal release now keeps the service ON (`ReleaseReport`); the
  `restored` event carries per-surface results.
- **Crash recovery:** `restore_pending` is persisted before the service is
  disabled; `surya-prof clean` and CLI `restore` release saver/input-suspend/
  thermal holds without a daemon.
- **Restore race closed:** the bridge gate closes at the IPC command and the
  blocked check is inside the state lock; `set_base` is rejected while
  restoring/disabled.
- **Thermal:** cleanup removes the map before configs, adopts marker-less
  owned maps, and uses an explicit write allowlist. Stale `sconfig=1` after
  performance mode off now reasserts the custom profile.
- **Structure:** Rust split into `platform`-style engine modules, `diagnose`,
  `daemon/run`, thermal/env/catalog/watcher/plan submodules. Kotlin gained
  pure `protocol` + `config` packages, typed events, one `ProfileId`, one
  `DaemonCommands`, `StockRestore`, and unit tests.
- **Guardrails:** `scripts/check.sh`, `build.sh`, `deploy.sh`, `arch-check.sh`,
  docs, LICENSE, top-level workspace guide. Host tests: **156 unit + 10 daemon
  E2E + 1 watcher**; Kotlin **15 JVM tests**.
- **Runtime hardening:** bounded stdout writer (backpressure cannot freeze the
  daemon), process timeouts for settings/getprop/dumpsys/logcat peeks, a
  `daemon.pid` single-writer guard, cached saver reads, and thermal select
  backoff + write-if-changed.
- **No background haptic:** the profile-apply `EFFECT_CLICK` vibration and
  the `VIBRATE` permission were removed. It fired on every `applied` event,
  including the 15 s in-place periodic confirmation, so the phone vibrated
  even with MIUI touch-vibration disabled.
- **Protocol v3:** `bypass_*` wire keys renamed to `input_suspend_*` (old
  `holds.json` is accepted via serde aliases).


## 0.5.0 — 2026-11-20 (MIUI thermal harmony)

- **Private thermal indices 60–63.** MIUI's PowerKeeper uses `sconfig` base
  IDs 20–25 (game-normal/video/demo/yuanshen) plus offsets +30/+100/+200/+500;
  its package map maps YouTube to 21, for example. The old custom indices
  20–23 could therefore be mistaken for MIUI scenarios (or vice versa). The
  four custom profiles moved to 60–63, with automatic migration of a v0.4.x
  takeover on the first sync. `mi_thermald` rejects map IDs above 64
  (verified on device), so 60–63 is the highest safe private range.
- **Vendor map generation.** The daemon decrypts
  `/vendor/etc/thermal-map.conf` (AES-128-CBC, same key as the configs),
  preserves every stock entry, adds 4K/8K fallbacks (`17` → `thermal-4k`,
  `18` → `thermal-camera`) when absent, and appends the four private entries.
  A future ROM entry is no longer lost by a hardcoded map.
- **MIUI scenario decoding.** `sconfig` is decoded into base scenario +
  performance/foreground/IEC flags. Yield policy: camera (12/17/18), phone
  (8), ARVR (15), and performance mode (1 or `thermal-global-mode` /
  `persist.sys.thermal.config`). Video/game/benchmark/navigation/unknown stay
  on the active Device Profile, so YouTube→Power Save and Game→Game remain
  effective.
- **Unknown-ID safety.** `mi_thermald` keeps the last config for an unknown
  `sconfig`; Service OFF now forces stock normal before removing the map.
  Cleanup accepts both legacy 20–23 and new 60–63 maps.
- **Diagnostics:** MIUI scenario label, performance/global mode, and the
  newest `mi_thermald` events (`thermal.dump` / `last_thermal.dump`) in a new
  card.
- **Doctor:** `thermal_takeover`, `miui_thermal_mode`, `thermal_log`,
  `battery_whitelist`, `appops_background`, and `millet_frozen` (the last
  three informational).
- **Settings:** live “Battery saver: no restrictions” check and request
  button (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`).
- **Scheduler R&D:** `research/scripts/audit_walt.sh` and
  `research/SCHEDULER-MIUI14.md`; no scheduler profile values shipped until
  the device audit + A/B run.
- **Device E2E (2026-11-20):** 60–63 map/decrypt verified, YouTube `sconfig
  21` kept custom powersave 62, camera 12 yielded, Epic Seven 61, MIUI
  performance mode yielded to 1, daemon exit restored `sconfig=0` and stock
  normal. Evidence: `research/DEVICE-E2E-2026-11-19.md`.
- **Host tests**: 153 unit + 10 E2E; clippy/fmt clean.

## 0.4.2 — 2026-11-20 (universal base on app return)

- Surya Profiler is no longer treated as a transient foreground package. It is
  a normal, unmapped app, so returning to it from a mapped app (e.g. YouTube)
  applies the universal Device Profile base again.
- `config_changed` (sent on every app resume) and the mtime reload now use the
  effective foreground: a real current app wins; only SystemUI/IME/permission
  overlays fall back to the app underneath. A stale YouTube mapping can no
  longer re-apply `powersave` while the profiler is in front.
- The foreground watcher drops logcat ring-buffer history from before its
  spawn, so a service restart cannot replay an old mapped-app resume event.
- Dynamic OFF still forces the base for every app; sleep, multi-window,
  MIUI-saver follow, thermal takeover and charging behavior are unchanged.
- **Host tests**: 130 unit + 9 E2E; clippy/fmt clean.

## 0.4.1 — 2026-11-20 (doctor battery-service check)

- `surya-prof doctor` adds `battery_service`: detects Android
  `BatteryService` overrides (`UPDATES STOPPED` from `dumpsys battery
  unplug/set ac`) and compares its level with the sysfs fuel gauge. A stale
  status bar is reported with `dumpsys battery reset` as the hint.
- No tuning/charging behavior change; informational check only.
- **Host tests**: 126 unit + 8 E2E; clippy/fmt clean.

## 0.4.0 — 2026-11-20 (custom thermal takeover)

Per-profile MIUI thermal takeover, driven by the extracted ROM and the
decrypted `mi_thermald` configs.

- **Custom thermal configs**: balance/game/powersave/sleep, installed as
  encrypted files under `/data/vendor/thermal/config` with a custom
  `thermal-map.conf` (private `sconfig` indices 20–23). Vendor files are never
  modified; stock entries remain the fallback.
- **Automatic**: the active Device Profile selects its thermal config; sleep
  selects the sleep config. Unknown/stock states fall back to MIUI.
- **MIUI scenario respect**: camera/phone/ARVR and any unknown `sconfig` are
  yielded to; the daemon reasserts the profile when MIUI returns to normal.
- **Service OFF**: removes marker-owned files, restores the captured
  `sconfig`, and gates the stop on cleanup success. `surya-prof thermal-clean`
  handles crash leftovers; a boot-time `0` always maps to stock normal.
- **Direct sensor**: CPU/GPU steps read `nvm-therm-adc` directly (the MIUI
  `VIRTUAL-SENSOR` is rejected on this boot); thresholds are floor-aware
  (big 1.8432 GHz / little 1.6128 GHz screen-on floors).
- **No charging changes**: every config keeps the stock `MONITOR-BAT`
  charging-current ladder unchanged. `input_suspend` remains R&D-only.
- **UI**: Settings → Advanced → “Custom thermal profiles” (default on);
  Diagnostics shows takeover state, active custom profile and yield reason.
- **Host tests**: 123 unit + 8 E2E; clippy/fmt clean.

## 0.3.0 — 2026-11-20 (thermal awareness)

Read-only visibility into MIUI's thermal policy, based on the extracted
`V14.0.2.0.SJGIDXM` ROM and the decrypted `mi_thermald` configs.

- **Telemetry**: `EnvSnapshot` now carries `thermal_sconfig` + resolved mode
  (`normal`/`phone`/`tgame`/`nolimits`/`camera`/`arvr`), `temp_state`,
  `screen_state`, quiet/NVM temperatures, CPU6/CPU7 cooling states and the
  effective little/big policy caps.
- **Diagnostics**: new "Thermal (MIUI)" card; the Home diagnostics row shows
  the current thermal mode.
- **Doctor**: `env_thermal_config` + `env_thermal_caps` checks.
- **Research**: `research/THERMAL-MIUI14.md` documents the encryption key,
  `sconfig` map, thresholds per config and the live device evidence.
- **No tuning change**: thermal nodes remain MIUI-owned; the app never writes
  `sconfig`, `temp_state` or `thermal-*.conf`.
- **Host tests**: 115 unit + 8 E2E.

## 0.2.0 — 2026-11-20 (slim build)

Intent: keep only Device Profile + Apps Profile, remove the experimental
surface, and make Service OFF a true stock restore.

- **Profiles**: 3 user profiles (Power Save, Balance, Game) + hidden Sleep.
  `boost` removed from the pack, CLI, config and UI.
- **Apps Profile**: one mapping per app (Default / Power Save / Balance /
  Game); `app_profiles`, bypass/DND/refresh fields and the detail screen are
  gone.
- **Config schema 2**: `enabled`, `dynamic`, `base_profile`, `app_map`,
  `rnd_input_suspend`. A schema-1 file is normalized on first load
  (`app_profiles[*].profile` is folded into `app_map`).
- **Service OFF = true stock restore**: release MIUI saver + R&D input
  suspend, write `stock.json` back, verify, then stop. A failed/unconfirmed
  restore keeps the service ON. No reboot. The daemon also restores on a
  clean exit while a profile is active.
- **MIUI saver follow** kept (Power Save-mapped app, visible/unlocked, not in
  split screen); it now restores the user's `low_power` value on release.
- **Multi-window** kept, simplified to the `dumpsys window` probe (the
  ProcessMonitor stream was silent for a real split).
- **R&D `input_suspend`**: one global Settings switch, per-session, released
  and cleared on Service OFF. `battery_charging_enabled` is forbidden.
- **Removed**: DND, refresh-rate follow + SF 1035 + dex helper, charge limit /
  charge-once, bypass policy + floor, battery/thermal guards, quiet hours,
  backup/import, jank boost, storage maintenance, MIUI performance mirror,
  game-mode checker, ultra-saver retire, app-side drift guard, biometric gate,
  usage-stats foreground fallback.
- **Host tests**: 114 unit + 8 E2E; clippy/fmt clean; Android debug APK
  builds.
- **Device E2E 2026-11-20**: 3 profiles, sleep/wake, app mapping, saver
  follow, multi-window (Balance, no saver), automation `SET_PROFILE`, R&D
  input suspend, true Service OFF restore, no reboot. Evidence:
  `research/DEVICE-E2E-2026-11-19.md`.

## 0.1.0 — 2026-11-19

First MIUI 14 / Android 12 port, derived from the MiFineTune architecture but
re-audited on the device.

- Rust `surya-prof` engine + daemon: 95-node catalog, MIUI 14 `FreqMax`
  floor lock, guard, snapshot/stock, apply/verify/restore, JSON-lines daemon.
- Profiles: Power Save, Balance, Game, Sleep, Boost.
- Android app: Compose Home/Apps/Settings/Diagnostics, FGS lifecycle,
  daemon client, QS tile, automation receiver, backup, biometric gate.
- MIUI 14 watchers: `wm_resume_activity` / `wm_set_resumed_activity`.
- Bridge: saver follow, per-app bypass/DND/refresh, charge guard, holds.
- Startup seed: logcat `wm_*` peek falls back to `dumpsys activity
  activities`; a cold event buffer applies the base instead of idling.
- Device E2E: profiles, sleep/wake, per-app mapping, refresh 60→90, DND,
  charge limit, automation, tile/notification stop. See
  `research/DEVICE-E2E-2026-11-19.md`.
- Host tests at the time: 148 unit + 16 E2E.
