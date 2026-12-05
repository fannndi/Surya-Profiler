# Device E2E checklist

Run after any engine/daemon/service change. Device: POCO X3 NFC (`surya`),
MIUI 14, root APatch.

## Build + deploy

```bash
./scripts/build.sh
./scripts/deploy.sh
```

## Core matrix

- [ ] `doctor` → `ok:true`; `thermal_takeover` pass; map has 18 entries.
- [ ] Base Balance: `sconfig=60`, `decrypt.txt` starts `[BAL-SS-CPU6]`.
- [ ] Video app (Mi Video/VLC, **not YouTube** — it may enter PIP) → Power Save `62`;
      log `keeping custom over MIUI video (21)`.
- [ ] Camera → yields to `12`; return → `60`.
- [ ] Epic Seven → Game `61`; return → `60`.
- [ ] Performance mode on → yields to `sconfig=1`; off **without touching
      sconfig** → reasserts `60`.
- [ ] Sleep (screen off) → `63`; wake → base.
- [ ] Split screen → Balance.
- [ ] MIUI saver follows a Power Save-mapped app, then restores the user value.
- [ ] R&D input-suspend ON → node `1`; Service OFF → `0`.
- [ ] Thread placement ON (Settings → Advanced) + a Game-mapped app in front:
      `UnityMain`/`UnityGfx*` show the pinned `Cpus_allowed_list`
      (`6-7` / `6`), other threads untouched; leave the app → all restored;
      Service OFF → restored again and `restored.affinity_ok=true`.
- [ ] Thread placement OFF → no `taskset` calls (log/strace) and no
      `affinity.json` entries.
- [ ] Per-app render scale: map a Game app to 80%; check `mCompatFrame`
      (e.g. 864×1920 at native, `mGlobalScale=1.25`) while `mFrame` stays
      native; aspect ratio/layout unchanged; Service OFF → `disable` and
      `downscale_ok=true`.
- [ ] Render scale prior capture: set 0.8 on a package via `cmd game
      downscale 0.8 <pkg>`, then configure 0.7; Service OFF must restore 0.8.
- [ ] Global display scale: preset `hd` (720×1600 @320); `wm size`/density
      read back; SystemUI/apps relayout; exact restore 1080×2400 @400 on Off.
      Check `hd-compact` (267) and 80% (864×1920 @320) too.
- [ ] Combination: `hd` + game 80% → `mCompatFrame=576×1280`, aspect 20:9;
      Service OFF restores both (`display_ok`/`downscale_ok`).
- [ ] Reboot while render/display holds are active; daemon reconciles, Service
      OFF restores; `downscale.json`/`display.json` empty afterwards.
- [ ] Service OFF (UI + notification action): `sconfig=0`, map/marker gone,
      `holds.json` all false, engine restore `18/18` (count depends on the
      installed pack), charging untouched.
- [ ] Daemon crash/stop path: `surya-prof clean` restores saver/input-suspend/
      thermal without the app.
- [ ] `battery_charging_enabled=1`, `low_power=0`.
- [ ] Sleep→wake with Game as base: `core_ctl` little cluster 6/6, not 2/6.
> Power usage was verified on surya on 2026-11-26 (0.11.0); see
> `docs/HISTORY.md` for the measurements. Re-run after engine changes.

- [ ] Daemon restart while a mapped game/video remains foreground: startup
      peek keeps the mapped profile, thermal index and render/affinity holds.
- [ ] Two rapid wake/unlock peeks completing out of order: newest result wins.
- [ ] Lock screen while a Game-mapped app is active: returns to universal base;
      unlock to the same app restores Game.
- [ ] With `mi_thermald` holding a lower CPU cap, re-tap the active profile:
      the stricter cap is preserved.
- [ ] Camera/phone/4K/8K offset scenarios (`112`/`108`/`117`/`118`): Service OFF
      and `thermal-clean` preserve the MIUI-owned scenario.
- [ ] Missing `holds.json` + live `input_suspend=1` + R&D switch enabled:
      startup releases the orphan to `0` before any new hold.
- [ ] Two simultaneous daemon startups: exactly one acquires `daemon.lock`.
- [ ] Power history with same-minute partials: reload preserves total duration,
      energy and attribution; a repeated `segment_id` is not double-counted.
- [ ] Legacy duplicate-minute history is merged and atomically rewritten on
      load; a zero-duration first reading updates peaks without adding a row.
- [ ] Long screen-off suspend: no fabricated bucket; coverage gap is visible.
- [ ] Kill/restart daemon while Power screen is open: snapshot/live resubscribe
      on the new connection.
- [ ] Power Clear with an undeletable temporary/file: UI receives an error and
      existing history is not reported as cleared.
- [ ] Power usage: Home → Power shows live `current_now`/voltage matching
      `su -c 'cat /sys/class/power_supply/battery/{current_now,voltage_now,status}'`
      (negative current = charging, positive = discharging).
- [ ] Plug/unplug: status, mA and watt flip within one 3 s sample; the
      chart's positive/negative segments match.
- [ ] R&D input_suspend ON while plugged: live card shows the bypass warning
      (and/or `battery_charging_enabled=0` guard warning); release restores.
- [ ] After 2 min in one app: the "By app" row appears with avg mA/W, temp and
      duration; "By profile" shows the active profile and Sleep after screen off.
- [ ] History file grows one line/minute under
      `/data/adb/suryaprofiler/power-history.jsonl`; Service restart reloads it.
- [ ] Clear: confirm dialog empties history/peaks, deletes both files, live
      sampling continues; no tuning/charging value changed.
- [ ] Service OFF: Power screen shows the service-off CTA; no new power
      samples/files are written (existing history persists). Force-stop/clean
      exit flushes the current bucket.
- [ ] `surya-prof apply` while the daemon is alive is rejected (single writer).
- [ ] Force-stop the app: `surya-prof status` shows `active=null`, `last_mode=restore`.
- [ ] `doctor --config /data/data/com.suryaprofiler/files/config.json`:
      deployed profiles + restore baseline pass.

## Battery insight + battery care (0.13 candidate)

- [ ] Diagnostics → Wake: `base=boot`, age matches uptime; Mark → lock 10 min
      → Wake: `base=mark`, age 10 min, app wake locks readable.
- [ ] Diagnostics → Drain: rows show package labels (not only `UID …`);
      `unit=mAh` on the normal path and `s` on the wake-lock fallback.
- [ ] Diagnostics → CPU: a 2 s sample names the foreground app; opening it
      again refreshes without freezing the UI.
- [ ] Diagnostics/Power → Battery: `health=Good`, level/temp/voltage match
      `dumpsys battery` and the Power live card.
- [ ] Temperature warning: set 40 °C, heat the battery → one notification;
      cool 3 °C → warning clears; heat again → warns again.
- [ ] Drain alert: screen off ≥1 h unplugged with ≥2% loss → notification;
      charging during the period suppresses it; the alert card lists it.
- [ ] Animation scale: 0.5 → `settings get global window_animation_scale`
      is 0.5; Service OFF restores the exact original (including a null key).
- [ ] Hibernate: select one game + one chat app, protect the chat app, screen
      off for the configured minutes → game background process gone, chat app
      still alive; charging suppresses the run; foreground app skipped.
- [ ] Wi-Fi keep ON: Wi-Fi on → screen off → `svc wifi disable` → daemon
      re-enables; Wi-Fi off at screen-off stays off; airplane mode respected.
- [ ] Service OFF: `restored.animation_ok=true`, `animation.json` empty,
      `wifi_keep` state cleared, no hibernate run; `doctor` still `ok:true`.
- [ ] Reboot/crash: `animation.json` and the wakeup mark are either restored
      or safely invalidated; no orphan `am` process.

## Privacy system mod (FLAG_SECURE + developer options)

Prerequisite: the pinned build (`V14.0.2.0.SJGIDXM`) and stock hashes in
`docs/PRIVACY.md`. The original `/system` files must remain unchanged.

- [ ] Settings → Privacy & anti-detection shows the privacy status; the build
      is supported and the card reports `Stock`/`Disabled`.
- [ ] Enable → status `Installed — reboot or apply now`; the patched copies +
      manifest exist under `/data/adb/suryaprofiler/privacy/` and the four
      scripts exist under `/data/adb/{post-mount,post-fs-data,boot-completed,service}.d/`.
- [ ] Apply now (or full reboot) → `active=true`; `/proc/mounts` shows both
      bind mounts and `sha256sum /system/framework/services.jar` equals the
      manifest patched hash.
- [ ] FLAG_SECURE test app: **stock** → `screencap` fails/0-byte; **active** →
      `screencap` succeeds and the capture shows the app content (red test
      activity). No original jar was modified (`privacy status` stock hash
      still matches after unmount).
- [ ] Disable → scripts removed, `installed=false`, `active=true` while the
      live mount remains; the card offers **Restore now** and **Reboot**.
- [ ] Restore now (`nsenter` umount + `ctl.restart zygote`) → stock hashes,
      `active=false`, `disabled=true`; a full reboot also returns stock.
- [ ] Boot script: reboot with the mod installed → `mounted ...`, then
      `already mounted ...` for the second copy; `boot-completed.d` clears
      `boot_count`. Corrupt the patched jar/change a stock hash → the script
      skips and the device boots stock.
- [ ] Uninstall the app → the boot script sees no
      `/data/app/*/com.suryaprofiler-*/base.apk` and mounts nothing on the
      next boot.
- [ ] Developer options: enable the master switch, select an app that reads
      `Settings.Global.DEVELOPMENT_SETTINGS_ENABLED` and `ADB_ENABLED`
      (test app or a detector). Open it → both read 0; `adb_enabled=0` drops
      adb (expected). Home/leave → daemon logs `developer options restored`
      and the real `1/1/0` values return.
- [ ] Service OFF while a target is in front → the three keys are restored,
      `dev_options_ok=true`; crash recovery (`holds.json`) restores them on
      the next daemon start.
- [ ] `surya-prof privacy status|install|remove|apply|unapply` JSON is valid;
      no command writes `/system`.

## CPU floor (0.14.0)

- [x] `doctor` reports `env_freq`; `diag` shows profile floor, live floor,
      MIUI `msm_performance` floor and the lowest advertised OPP.
- [x] Apply Balance while MIUI holds `1612800/1843200`: the daemon stages
      `scaling_min_freq=576000/652800` (live still shows the QoS), and
      `state.written` records the staged value.
- [x] Screen off: after the grace, Sleep is active with `powersave`,
      floors/caps `576000/1017600` and `652800/1324800`, `sconfig=63`,
      `msm_performance` all zero.
- [x] Wake while locked: Balance (`schedutil`, caps `1708800/1939200`) is
      applied immediately; no 12 s supervisor wait.
- [x] Power Save → Balance raises the caps from `1612800/1843200` to
      `1708800/1939200`; Game writes `performance` and `1804800/2304000`.
- [x] `insight cpufreq` returns both policies, `at_floor_pct`, and the state
      list; the 300000 state is shown but has 0% (never selected).
- [x] Service OFF restores 18/18, `sconfig=0`, `active=null`, stock caps
      `1804800/2304000`, all holds OK.
- [ ] Re-check on a stock 4.14.190 kernel (the audit device is 4.14.206).

## Stale QoS release (0.15.0, opt-in)

- [x] Enable Settings → Advanced → “Release stale MIUI CPU floor
      (experimental)” (`qos_release=true`), service ON, active Balance.
- [x] Wake/keep idle until `msm_performance.cpu_min_freq` has been high and
      unchanged for 60 s → daemon logs `qos release: stale MIUI floor … -> 0`;
      `scaling_min_freq` becomes 576000/652800.
- [x] MIUI re-applies the floor later; the daemon releases it again after the
      grace (bounded cycle, not a tight fight).
- [x] Only `cpu_min_freq` is written: `sched_boost`, `cpu_max_freq`,
      `cpu_boost` and thermal remain untouched.
- [x] Game/video/camera/phone/split and `load1 ≥ 1.5` skip the release.
- [x] Toggle OFF stops further writes; a reboot resets the module parameter.
- [ ] Re-check on a stock 4.14.190 kernel (the audit device is 4.14.206).

## QoS release telemetry (0.16.0)

- [x] `qos_release=true`, service ON, active Balance, screen on/unlocked,
      launcher foreground. Force-stop DevCheck: its sysfs polling keeps the
      little cluster up and biases `scaling_cur_freq`.
- [x] After the 60 s grace `msm_performance.cpu_min_freq` reads all zero;
      `scaling_min_freq` is 576000/652800.
- [x] 210 × 2 s samples over 7 min: floor low 87.6% (184), high 12.4%
      (26, one 60 s episode at 1248/979); `time_in_state` delta policy0
      74.4% at 576 MHz, 13.8% at 1248 MHz, 5.9% at 1708 MHz; policy6 84.9%
      at 652 MHz, 13.5% at 979 MHz, 0.7% at 1939 MHz.
- [x] A re-applied floor is released again; the read-back race does not arm
      the five-minute backoff.
- [x] The first five-minute summary logs `floor low 52% of 21 samples
      (2 writes, 60 s grace)`; the next `floor low 100% of 20 samples
      (0 writes, 60 s grace)`.
- [ ] Decide whether the remaining 12.4% high (one 60 s grace per re-apply)
      justifies an opt-in aggressive 3 s mode or an idle max cap.

## Adaptive QoS release (0.17.0)

- [x] `qos_release=true` + `qos_release_adaptive=true`, service ON, Balance,
      screen on/unlocked, launcher foreground; DevCheck force-stopped.
- [x] 210 × 2 s over 7 min: floor low 100%; `time_in_state` delta policy0
      88.1% at 576 MHz (1.1% 1248, 5.4% 1708), policy6 98.8% at 652 (0.1%
      979, 0.4% 1939).
- [x] Five-minute summaries: 96% of 62 samples then 100% of 57, both with
      `adaptive 3 s quiet`.
- [x] 16× `yes` contention: PSI `some avg10` 38.3%, floor stays high; after
      the load stops and PSI <5, the daemon releases with `load1` still 2.23.
- [x] `insight uid` returns the top 30 UIDs and the little/big frequency mix.
- [x] `trace qos --seconds 10` captures the root `perf@2.2-servic` writer
      (8 events: 1804/2304 launch, 1248/979 re-apply) and the daemon
      `surya-prof` (4 releases to 576/652); `<...>` comms resolve via
      `/proc/<pid>/comm`.
- [x] Safe mode still passes the host E2E (60 s unchanged) and the 0.16
      device evidence.
- [ ] Physical tap: tap/scroll keeps the floor, then 3–6 s after the last
      touch it releases. `adb input` does not increment the hardware
      `NVT-ts` IRQ; the adaptive state machine is unit-tested and the host
      E2E covers the quiet/PSI gates, but the hardware tap needs a human.
- [ ] Re-check on a stock 4.14.190 kernel (the audit device is 4.14.206).

## Reboot (optional)

- [ ] Service ON survives reboot; boot receiver starts the daemon.
- [ ] No `holds.json` leftovers after a clean stop.

Evidence goes into `docs/HISTORY.md` (dated section).
