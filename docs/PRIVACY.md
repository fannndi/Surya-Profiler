# Privacy & anti-detection (system mod)

Status: implemented and device-verified 2026-11-27 on **surya / MIUI 14
V14.0.2.0.SJGIDXM / Android 12 / APatch**. This is a separate **System Mod**
scope: it is not part of the Device Profile lifecycle and Service OFF does not
touch it.

## Scope

Two features:

1. **Screenshots in secure apps** — remove `FLAG_SECURE` blocking at the
   window-manager level (screenshots, MediaProjection/screen recording,
   recents snapshots).
2. **Hide developer options** — a selected app reads Developer options / USB
   debugging as off while it is in front; the user's real values return when
   it leaves.

The framework patch is **window-level only**. `SurfaceView.setSecure()` and
DRM/secure-video surfaces are deliberately not touched (see Limitations).

## Target build (hash gate)

The ROM files are never written. The installer reads the device's own jars,
patches a copy in `/data`, and the boot script bind-mounts the copy over the
stock path before zygote.

| File | Stock SHA-256 |
|---|---|
| `/system/framework/services.jar` | `2205c7e77e62e002b25713385dd2fbd27268a009ad562cc7d495d2df6ca6799f` |
| `/system/framework/miui-services.jar` | `ce0395d92e8e052807c6ef519e4d6f800edb35251f6e5874896b0a97d0fc47c2` |

Build: `V14.0.2.0.SJGIDXM`. Any mismatch refuses the install (fail closed).

## RE findings

`services.jar` → `com.android.server.wm.WindowState`:

```java
boolean isSecureLocked() {
    if ((mAttrs.flags & FLAG_SECURE) != 0) return true;
    return !DevicePolicyCache.getInstance().isScreenCaptureAllowed(...);
}
```

Callers include `WindowStateAnimator.createSurfaceLocked` (surface flag
`eSecure=0x80`), `WindowManagerService.relayoutWindow`,
`DisplayContent.hasSecureWindowOnScreen`, `TaskSnapshotController
createTaskSnapshot` and `RootWindowContainer.setSecureSurfaceState`.

MIUI adds a second gate in `miui-services.jar` →
`com.android.server.wm.WindowStateAnimatorImpl`:

```java
public boolean isAllowedDisableScreenshot(WindowState w) {
    return (w.mAttrs.extraFlags & 0x800000) != 0;
}
```

When true, `createSurfaceLocked` adds surface flag `0x40` (skip screenshot).
Both methods are patched to return `false`.

The patcher is in-place: the method keeps its original `insns_size`, the body
becomes `const/4 v0, 0` + `return v0` + `nop` padding, `debug_info_off=0`, and
the DEX header SHA-1/Adler-32 are refreshed. No offset moves; the other jar
entries are copied byte-for-byte. Compact dex and methods with try/catch are
refused.

## Install / boot flow

`privacy install` (root):

1. Verify build + stock hashes.
2. Patch the relevant `classes*.dex` in `services.jar` (+ `miui-services.jar`
   when present), verify the body, repack to
   `/data/adb/suryaprofiler/privacy/`.
3. `chcon u:object_r:system_file:s0` the patched copies.
4. Write `manifest.json` (stock/patched hashes, component, dex entry).
5. Write the boot scripts (not a Magisk/APatch module):
   - `/data/adb/post-mount.d/surya_privacy.sh` (APatch: after OverlayFS)
   - `/data/adb/post-fs-data.d/surya_privacy.sh` (Magisk/KernelSU fallback)
   - `/data/adb/boot-completed.d/surya_privacy_reset.sh` (counter reset)
   - `/data/adb/service.d/surya_privacy_reset.sh` (Magisk/KernelSU reset)

The boot script:

- exits when the app is uninstalled (`/data/app/*/com.suryaprofiler-*/base.apk`)
  or a `disable` sentinel exists;
- increments a boot counter once per boot id; after 3 consecutive boots
  without a `boot-completed` reset it touches `disable` and skips (bootloop
  guard);
- verifies the stock hash, the patched hash, then
  `mount -o bind <patched> <stock>`;
- if the mount is denied, tries a scoped `magiskpolicy --live` rule
  (`allow magisk system_file:file mounton`) once, then logs and gives up;
- is idempotent: the second copy sees `already mounted` (the mount survives
  the overlay) or remounts after the overlay.

On this device both APatch copies run; the boot-id guard prevents double
counting. The mount is visible in init's namespace, so zygote/system_server
inherits it.

## Apply / restore without a full reboot

- `privacy apply`: if not active, mounts the patched copies in init's
  namespace (`nsenter -t 1 -m -- mount -o bind ...`) and restarts zygote
  (`setprop ctl.restart zygote`). This is a UI/Android restart, not a kernel
  reboot; the boot script still covers the next full boot.
- `privacy unapply`: unmounts the two paths in init's namespace and restarts
  zygote. Stock classes are reloaded.
- `privacy remove`: removes the boot scripts, writes the `disable` sentinel,
  and leaves the patched copies + manifest in place while the live mount is
  still active. `privacy status` then reports `installed=false, active=true`;
  the UI shows "Restore now" and "Reboot". After `unapply`/reboot the status
  is stock. A later `install` overwrites the copies.
- `privacy status`: JSON with `supported`, `installed`, `active`,
  `pending_reboot`, `disabled`, `reason`, `build`, `target_build` and the
  per-component live/patched hashes.

## Hide developer options

Read by apps through `Settings.Global`:

- `development_settings_enabled`
- `adb_enabled`
- `adb_wifi_enabled`

Enabled per app in Settings → Privacy & anti-detection → Choose apps. The
daemon gate is: service enabled + Dynamic ON + screen visible & unlocked + no
split screen + the selected app is in front (or pre-armed by
`am_proc_start`). The first engage captures the three values (write-ahead
`holds.json`), writes `0` to the non-zero keys, and re-asserts if something
turns one back on. Restore happens on leave, lock, screen-off, Service OFF,
clean exit and crash recovery.

`adb_enabled=0` stops adbd while the target app is in front; this is by
design and drops the current adb session. The real value returns on leave.

Limitations: an app that checks the values in `Application.onCreate` can race
the `am_proc_start` write; apps that check `ro.debuggable`, build type or
adbd directly are not covered; the change is observable by a settings
observer.

## Safety

- No `/system` write, no module, no flashing. The original files stay intact.
- Hash gate + manifest verification; a patched copy that does not match is
  never mounted.
- 3-strike boot counter + `disable` sentinel. Manual rescue: create
  `/data/adb/suryaprofiler/privacy/disable` or remove the four scripts.
- Uninstall the app → the boot script sees no package and mounts nothing.
- OTA/build change → the boot script skips on the stock-hash mismatch; the
  app reports `reason` and refuses to install until rebuilt for the new jars.
- SELinux: the copy is relabelled `system_file`; the bind mount and
  `chcon` were verified on this device without policy changes. The scoped
  `magiskpolicy` retry exists only as a fallback.
- Soft restart risk: `apply`/`unapply` kills all apps like a zygote restart;
  the boot script is the reliable path.

## Limitations

- Window-level only: `SurfaceView.setSecure()`/DRM surfaces can still block
  capture, and Widevine L1 content may stay protected.
- Removing FLAG_SECURE is a security downgrade: any screen capture can read
  screens that the app marked secure.
- This does not fix Play Integrity, root detection, or app-specific
  anti-tampering.
- The mount is volatile; it must be re-applied at every boot (the script
  does it).
- The dev-options spoof is best-effort at process start and does not spoof
  kernel/adbd properties.

## Device E2E — 2026-11-27

- `privacy install` → `installed=true, pending_reboot=true`; full reboot →
  `active=true`, `/proc/mounts` shows both bind mounts, live hashes equal the
  manifest's patched hashes.
- A `FLAG_SECURE` test activity (`test.secure`) showed the **stock** state:
  `screencap` failed (rc 1, 0-byte file) while the secure window was in
  front. With the mount active, `screencap` succeeded and the center pixel
  was the activity's red `(200,30,30)`; the same test app also read
  `dev=0 adb=0 wifi=0` while selected.
- `am_proc_start`/foreground engage wrote the three keys to `0`; adb dropped
  (the intended `adb_enabled=0`), and on leaving the app the daemon logged
  `developer options restored` and the real `1/1/0` values returned.
- `privacy remove` keeps the live mount and manifest; the UI shows
  `active=true` + "Restore now". `privacy unapply` (`nsenter` umount +
  `ctl.restart zygote`) restored the stock hashes without a full reboot.
- `privacy install` + `privacy apply` from stock re-mounted the copies and
  restarted zygote; `active=true` after the restart.
- The boot script logged `mounted ...` then `already mounted ...` on the
  second (post-fs-data) copy; `boot-completed.d` cleared the counter.

Fixture: `core/tests/fixtures/privacy/target.dex` (assembled from smali) is
used by the host DEX/jar tests. The real-jar test is opt-in via
`SURYAPROFILER_PRIVACY_JAR`.
