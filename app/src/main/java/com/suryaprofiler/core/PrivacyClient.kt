package com.suryaprofiler.core

import org.json.JSONObject

/**
 * Read-only mirror of `surya-prof privacy status`, plus the three root
 * actions. The CLI is the single writer (it patches /data and installs the
 * boot script); this client only parses its JSON.
 */
data class PrivacyStatus(
    val build: String?,
    val targetBuild: String?,
    val supported: Boolean,
    val installed: Boolean,
    val active: Boolean,
    val pendingReboot: Boolean,
    val disabled: Boolean,
    val reason: String?,
) {
    val headline: String
        get() = when {
            active -> "Active — secure screenshots allowed"
            pendingReboot -> "Installed — reboot or apply now"
            installed && !supported -> "Installed for a different build"
            !supported -> "Unsupported build"
            disabled -> "Disabled — stock behaviour"
            else -> "Stock — screenshots blocked"
        }
}

object PrivacyClient {
    private const val BIN = RootBridge.BIN

    fun status(): PrivacyStatus = run("status", 30_000)

    /** Patch the live framework into /data and install the boot script. */
    fun install(): PrivacyStatus = run("install", 180_000)

    /** Remove the scripts/patched copies (live mount until reboot). */
    fun remove(): PrivacyStatus = run("remove", 30_000)

    /** Mount now + restart zygote, or unmount now + restart zygote. */
    fun applyNow(): Boolean = action("apply")
    fun unapplyNow(): Boolean = action("unapply")

    fun reboot() {
        Tuner.bridge.sh("svc power reboot >/dev/null 2>&1 || /system/bin/reboot", 10_000)
    }

    private fun action(name: String): Boolean {
        val r = Tuner.bridge.sh("$BIN privacy $name", 30_000)
        // The zygote restart can kill the CLI before it prints; status is
        // re-read by the caller after the device settles.
        return r.ok || r.code == 137 || r.code == 143 || r.out.contains("\"supported\"")
    }

    private fun run(name: String, timeout: Long): PrivacyStatus {
        val r = Tuner.bridge.sh("$BIN privacy $name", timeout)
        val start = r.out.indexOf('{')
        val end = r.out.lastIndexOf('}')
        if (start < 0 || end <= start) {
            throw IllegalStateException(
                r.out.trim().ifBlank { "privacy $name failed (code ${r.code})" }
            )
        }
        val json = JSONObject(r.out.substring(start, end + 1))
        return PrivacyStatus(
            build = json.optString("build").ifBlank { null },
            targetBuild = json.optString("target_build").ifBlank { null },
            supported = json.optBoolean("supported", false),
            installed = json.optBoolean("installed", false),
            active = json.optBoolean("active", false),
            pendingReboot = json.optBoolean("pending_reboot", false),
            disabled = json.optBoolean("disabled", false),
            reason = if (json.isNull("reason")) null else json.optString("reason").ifBlank { null },
        )
    }
}
