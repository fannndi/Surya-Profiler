package com.suryaprofiler.protocol

import org.json.JSONObject

/** One parsed daemon -> app event. Unknown/future events are non-fatal. */
sealed interface DaemonEvent {
    data class Hello(val version: Int, val pid: Int) : DaemonEvent

    data class State(val state: Snapshot) : DaemonEvent

    data class Applied(
        val profile: String,
        val reason: String,
        val srcPkg: String?,
        val ok: Boolean,
        val applied: Boolean,
        val wrote: Int,
        val verified: Int,
        val failed: Int,
        /** First concrete failure from the daemon (null when ok). */
        val error: String? = null,
        val ms: Long,
        val settleMs: Long,
    ) : DaemonEvent

    data class Restored(
        val ok: Boolean,
        val wrote: Int,
        val verified: Int,
        val failed: Int,
        val saverOk: Boolean,
        val inputSuspendOk: Boolean,
        val devOptionsOk: Boolean = true,
        val thermalOk: Boolean,
        val affinityOk: Boolean,
        val downscaleOk: Boolean,
        val displayOk: Boolean,
        val animationOk: Boolean = true,
    ) : DaemonEvent

    data class Env(val env: EnvSnapshot) : DaemonEvent

    data class Wakeups(val snapshot: WakeupsSnapshot) : DaemonEvent
    data class TopDrain(val snapshot: TopDrainSnapshot) : DaemonEvent
    data class CpuNow(val snapshot: CpuNowSnapshot) : DaemonEvent
    data class Cpufreq(val snapshot: CpufreqSnapshot) : DaemonEvent
    data class Uid(val snapshot: UidSnapshot) : DaemonEvent
    data class Report(val snapshot: ReportSnapshot) : DaemonEvent
    data class Battery(val snapshot: BatteryHealthSnapshot) : DaemonEvent

    data class Alert(
        val kind: String,
        val title: String,
        val body: String,
        val notify: Boolean,
    ) : DaemonEvent

    data class Power(val snapshot: PowerSnapshot) : DaemonEvent

    data class PowerLive(
        val sample: PowerSample,
        val bucket: PowerBucket?,
    ) : DaemonEvent

    data class Diag(
        val diag: DiagInfo?,
        val env: EnvSnapshot?,
    ) : DaemonEvent

    data class Stats(
        val entries: List<StatEntry>,
        val heals: HealsInfo,
    ) : DaemonEvent

    data class Decision(
        val trigger: String,
        val action: String,
        val profile: String?,
        val reason: String?,
    ) : DaemonEvent

    data class Error(val msg: String) : DaemonEvent

    data object Pong : DaemonEvent
    data object Bye : DaemonEvent

    data class Unknown(val raw: JSONObject) : DaemonEvent

    data class Snapshot(
        val screenOn: Boolean,
        val locked: Boolean,
        val multiWindow: Boolean,
        val secondWindow: String?,
        val foreground: String?,
        val active: String?,
        val reason: String?,
        val srcPkg: String?,
        val scenario: String? = null,
    )

    companion object {
        fun parse(json: JSONObject): DaemonEvent = when (json.optString("event")) {
            "hello" -> Hello(json.optInt("version"), json.optInt("pid"))

            "state" -> {
                val s = json.optJSONObject("state") ?: JSONObject()
                State(
                    Snapshot(
                        screenOn = s.optBoolean("screen_on"),
                        locked = s.optBoolean("locked"),
                        multiWindow = s.optBoolean("multi_window"),
                        secondWindow = s.strOrNull("second_window"),
                        foreground = s.strOrNull("foreground"),
                        active = s.strOrNull("active"),
                        reason = s.strOrNull("reason"),
                        srcPkg = s.strOrNull("src_pkg"),
                        scenario = s.strOrNull("scenario"),
                    ),
                )
            }

            "applied" -> Applied(
                profile = json.optString("profile"),
                reason = json.optString("reason"),
                srcPkg = json.strOrNull("src_pkg"),
                ok = json.optBoolean("ok"),
                applied = json.optBoolean("applied", true),
                wrote = json.optInt("wrote"),
                verified = json.optInt("verified"),
                failed = json.optInt("failed"),
                error = json.strOrNull("error"),
                ms = json.optLong("ms"),
                settleMs = json.optLong("settle_ms"),
            )

            "restored" -> Restored(
                ok = json.optBoolean("ok"),
                wrote = json.optInt("wrote"),
                verified = json.optInt("verified"),
                failed = json.optInt("failed"),
                saverOk = json.optBoolean("saver_ok", true),
                inputSuspendOk = json.optBoolean("input_suspend_ok", true),
                devOptionsOk = json.optBoolean("dev_options_ok", true),
                thermalOk = json.optBoolean("thermal_ok", true),
                affinityOk = json.optBoolean("affinity_ok", true),
                downscaleOk = json.optBoolean("downscale_ok", true),
                displayOk = json.optBoolean("display_ok", true),
                animationOk = json.optBoolean("animation_ok", true),
            )

            "env" -> Env(DiagnosticsParse.env(json))

            "wakeups" -> InsightParse.wakeups(json)?.let(::Wakeups) ?: Unknown(json)
            "top_drain" -> InsightParse.topDrain(json)?.let(::TopDrain) ?: Unknown(json)
            "cpu_now" -> InsightParse.cpuNow(json)?.let(::CpuNow) ?: Unknown(json)
            "cpufreq" -> InsightParse.cpufreq(json)?.let(::Cpufreq) ?: Unknown(json)
            "uid" -> InsightParse.uid(json)?.let(::Uid) ?: Unknown(json)
            "report" -> ReportParse.report(json)?.let(::Report) ?: Unknown(json)
            "battery" -> InsightParse.battery(json)?.let(::Battery) ?: Unknown(json)

            "alert" -> Alert(
                kind = json.optString("kind"),
                title = json.optString("title"),
                body = json.optString("body"),
                notify = json.optBoolean("notify"),
            )

            "power" -> Power(PowerParse.snapshot(json))

            "power_live" -> {
                val sample = json.optJSONObject("sample")?.let(PowerParse::sample)
                if (sample == null) {
                    Unknown(json)
                } else {
                    PowerLive(
                        sample = sample,
                        bucket = json.optJSONObject("bucket")?.let(PowerParse::bucket),
                    )
                }
            }

            "diag" -> Diag(
                diag = DiagnosticsParse.diag(json),
                env = json.optJSONObject("diag")
                    ?.optJSONObject("env")
                    ?.let(DiagnosticsParse::envObject),
            )

            "stats" -> Stats(
                entries = DiagnosticsParse.stats(json),
                heals = DiagnosticsParse.heals(json),
            )

            "decision" -> Decision(
                trigger = json.optString("trigger"),
                action = json.optString("action"),
                profile = json.strOrNull("profile"),
                reason = json.strOrNull("reason"),
            )

            "error" -> Error(json.optString("msg"))
            "pong" -> Pong
            "bye" -> Bye
            else -> Unknown(json)
        }
    }
}
