package com.suryaprofiler.ui

import com.suryaprofiler.protocol.PowerBucket
import com.suryaprofiler.protocol.PowerPeak
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Pure power aggregation for the chart, per-app/profile rows and sessions. */

internal data class PowerPoint(val tMs: Long, val mw: Double, val screenOn: Boolean)

internal data class PowerRange(val minMw: Double, val maxMw: Double)

internal fun bucketMw(b: PowerBucket): Double? {
    if (b.avgUv <= 0) return null
    return b.avgUa.toDouble() * b.avgUv.toDouble() / 1_000_000_000.0
}

/** History + live buckets, merged by minute for legacy rows or by segment. */
internal fun powerPoints(
    history: List<PowerBucket>,
    live: List<PowerBucket>,
    windowS: Long,
    nowMs: Long,
): List<PowerPoint> {
    val cutoff = nowMs - windowS.coerceAtLeast(1) * 1000
    return mergeBuckets(history, live)
        .asSequence()
        .filter { it.tMs >= cutoff }
        .mapNotNull { b -> bucketMw(b)?.let { PowerPoint(b.tMs, it, b.screenOn) } }
        .toList()
}

/** Data-driven y-range that always includes zero and pads 10 %. */
internal fun chartRange(points: List<PowerPoint>): PowerRange {
    if (points.isEmpty()) return PowerRange(-1_000.0, 1_000.0)
    var lo = min(0.0, points.minOf { it.mw })
    var hi = max(0.0, points.maxOf { it.mw })
    if (hi - lo < 100.0) {
        lo -= 50.0
        hi += 50.0
    }
    val pad = (hi - lo) * 0.1
    return PowerRange(lo - pad, hi + pad)
}

internal data class AppPowerStat(
    val pkg: String,
    val durMs: Long,
    val avgUa: Double,
    val avgMw: Double,
    val avgTempC: Double?,
    val maxTempC: Float?,
)

private class Acc {
    var durMs = 0L
    var uaWeighted = 0.0
    var mwWeighted = 0.0
    var tempWeighted = 0.0
    var tempDur = 0L
    var maxTemp: Float? = null
}

/** Screen-on foreground attribution (the daemon stores the dominant pkg). */
internal fun appStats(buckets: List<PowerBucket>): List<AppPowerStat> {
    val acc = HashMap<String, Acc>()
    for (b in buckets) {
        if (!b.screenOn) continue
        val pkg = b.pkg ?: continue
        val mw = bucketMw(b) ?: continue
        val dur = b.durMs.coerceAtLeast(1)
        val a = acc.getOrPut(pkg) { Acc() }
        a.durMs += dur
        a.uaWeighted += b.avgUa.toDouble() * dur
        a.mwWeighted += mw * dur
        b.avgTempC?.let {
            a.tempWeighted += it * dur
            a.tempDur += dur
        }
        b.maxTempC?.let { a.maxTemp = max(a.maxTemp ?: it, it) }
    }
    return acc.map { (pkg, a) ->
        AppPowerStat(
            pkg = pkg,
            durMs = a.durMs,
            avgUa = if (a.durMs > 0) a.uaWeighted / a.durMs else 0.0,
            avgMw = if (a.durMs > 0) a.mwWeighted / a.durMs else 0.0,
            avgTempC = if (a.tempDur > 0) a.tempWeighted / a.tempDur else null,
            maxTempC = a.maxTemp,
        )
    }.sortedWith(compareByDescending<AppPowerStat> { it.avgMw }.thenByDescending { it.durMs })
}

/** One completed screen-off period with a usable start/end percentage. */
internal data class ScreenOffDrain(
    val startMs: Long,
    val endMs: Long,
    val pctStart: Int,
    val pctEnd: Int,
    val pctLost: Int,
    val minutes: Long,
    val ratePerHour: Double,
    /** The screen-off period is still running (the last bucket is off). */
    val ongoing: Boolean = false,
)

/** Groups contiguous screen-off buckets (>= 30 min) into drain periods. */
internal fun screenOffDrains(buckets: List<PowerBucket>): List<ScreenOffDrain> {
    val sorted = buckets.filter { it.durMs > 0 }.sortedBy { it.startMs ?: it.tMs }
    val out = mutableListOf<ScreenOffDrain>()
    var start: Long? = null
    var firstPct: Int? = null
    var lastPct: Int? = null
    var end = 0L
    fun emit(ongoing: Boolean = false) {
        val s = start ?: return
        val a = firstPct
        val b = lastPct
        val minutes = (end - s).coerceAtLeast(0) / 60_000
        if (a != null && b != null && minutes >= 30) {
            val lost = (a - b).coerceAtLeast(0)
            out += ScreenOffDrain(
                startMs = s,
                endMs = end,
                pctStart = a,
                pctEnd = b,
                pctLost = lost,
                minutes = minutes,
                ratePerHour = lost * 60.0 / minutes,
                ongoing = ongoing,
            )
        }
        start = null
        firstPct = null
        lastPct = null
    }
    for (b in sorted) {
        if (b.screenOn) {
            emit()
            continue
        }
        // Charging is not screen-off drain; a negative current means net
        // charge into the battery (device sign).
        if (b.avgUa < -20_000) {
            emit()
            continue
        }
        // A daemon/SIGKILL/Service-OFF gap must not be counted as represented
        // screen-off time. Split the period at a gap wider than two buckets.
        val bucketStart = b.startMs ?: b.tMs
        if (start != null && bucketStart - end > 2 * 60_000) {
            emit()
        }
        if (start == null) {
            start = bucketStart
            firstPct = b.pct
        }
        end = b.endMs ?: (b.tMs + b.durMs)
        b.pct?.let { lastPct = it }
    }
    emit(ongoing = start != null)
    return out
}

internal data class ProfilePowerStat(
    val profile: String,
    val durMs: Long,
    val avgMw: Double,
    val avgUa: Double,
)

/** Every bucket, including screen-off `sleep`; shows which profile costs more. */
internal fun profileStats(buckets: List<PowerBucket>): List<ProfilePowerStat> {
    val acc = HashMap<String, Acc>()
    for (b in buckets) {
        val profile = b.profile ?: continue
        val mw = bucketMw(b) ?: continue
        val dur = b.durMs.coerceAtLeast(1)
        val a = acc.getOrPut(profile) { Acc() }
        a.durMs += dur
        a.uaWeighted += b.avgUa.toDouble() * dur
        a.mwWeighted += mw * dur
    }
    return acc.map { (profile, a) ->
        ProfilePowerStat(
            profile = profile,
            durMs = a.durMs,
            avgMw = if (a.durMs > 0) a.mwWeighted / a.durMs else 0.0,
            avgUa = if (a.durMs > 0) a.uaWeighted / a.durMs else 0.0,
        )
    }.sortedByDescending { it.avgMw }
}

internal data class ScenarioPowerStat(
    val scenario: String,
    val durMs: Long,
    val avgMw: Double,
    val avgUa: Double,
)

/** Usage per scenario label (daemon observer): sleep, video, game, split… */
internal fun scenarioStats(buckets: List<PowerBucket>): List<ScenarioPowerStat> {
    val acc = HashMap<String, Acc>()
    for (b in buckets) {
        val scenario = b.scenario ?: continue
        val mw = bucketMw(b) ?: continue
        val dur = b.durMs.coerceAtLeast(1)
        val a = acc.getOrPut(scenario) { Acc() }
        a.durMs += dur
        a.uaWeighted += b.avgUa.toDouble() * dur
        a.mwWeighted += mw * dur
    }
    return acc.map { (scenario, a) ->
        ScenarioPowerStat(
            scenario = scenario,
            durMs = a.durMs,
            avgMw = if (a.durMs > 0) a.mwWeighted / a.durMs else 0.0,
            avgUa = if (a.durMs > 0) a.uaWeighted / a.durMs else 0.0,
        )
    }.sortedByDescending { it.avgMw }
}
