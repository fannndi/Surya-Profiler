package com.suryaprofiler.protocol

import org.json.JSONObject

/**
 * One place that builds every app -> daemon command. Keeping the wire strings
 * here (instead of scattered `JSONObject().put("cmd", ...)` calls) is what
 * lets the protocol be grepped, versioned and contract-tested.
 */
object DaemonCommands {
    /** Must match `core/src/daemon/proto.rs::VERSION`. */
    const val PROTOCOL_VERSION = 4

    const val INSIGHT_WAKEUPS = "wakeups"
    const val INSIGHT_TOPDRAIN = "topdrain"
    const val INSIGHT_CPUNOW = "cpunow"
    const val INSIGHT_CPUFREQ = "cpufreq"
    const val INSIGHT_UID = "uid"
    const val INSIGHT_REPORT = "report"
    const val INSIGHT_BATTERY = "battery"

    fun hello() = JSONObject().put("cmd", "hello")

    fun diag() = JSONObject().put("cmd", "diag")

    fun stats() = JSONObject().put("cmd", "stats")

    /** Power history; [watch] also starts/stops the live sample stream. */
    fun power(watch: Boolean, windowS: Long = 86_400) = JSONObject()
        .put("cmd", "power")
        .put("watch", watch)
        .put("window_s", windowS)

    fun powerClear() = JSONObject().put("cmd", "power_clear")

    /** On-demand read-only insight; [mark] saves a wakeup baseline. */
    fun insight(kind: String, mark: Boolean = false) = JSONObject()
        .put("cmd", "insight")
        .put("kind", kind)
        .put("mark", mark)

    fun configChanged() = JSONObject().put("cmd", "config_changed")

    fun userPresent() = JSONObject().put("cmd", "user_present")

    fun screen(on: Boolean, locked: Boolean) = JSONObject()
        .put("cmd", "screen")
        .put("on", on)
        .put("locked", locked)

    fun setBase(profile: ProfileId) = JSONObject()
        .put("cmd", "set_base")
        .put("profile", profile.wire)

    fun restore() = JSONObject().put("cmd", "restore")

    fun shutdown() = JSONObject().put("cmd", "shutdown")
}
