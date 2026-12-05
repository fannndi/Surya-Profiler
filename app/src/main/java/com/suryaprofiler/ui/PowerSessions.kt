package com.suryaprofiler.ui

import com.suryaprofiler.protocol.PowerBucket
import com.suryaprofiler.protocol.PowerPeak
import kotlin.math.abs
import kotlin.math.max

internal data class ChargeSession(
    val startMs: Long,
    val endMs: Long,
    val startPct: Int?,
    val endPct: Int?,
    val addedMah: Double,
    val peakMw: Double,
    val durMs: Long,
    val ongoing: Boolean,
)

private class SessionAcc {
    var startMs = 0L
    var endMs = 0L
    var startPct: Int? = null
    var endPct: Int? = null
    var addedMah = 0.0
    var peakMw = 0.0
    var durMs = 0L

    fun add(b: PowerBucket) {
        val dur = b.durMs.coerceAtLeast(1)
        if (durMs == 0L) {
            startMs = b.tMs
            startPct = b.pct
        }
        endMs = b.endMs ?: (b.tMs + dur)
        durMs += dur
        b.pct?.let { endPct = it }
        addedMah += (-b.avgUa / 1000.0) * (dur / 3_600_000.0)
        if (b.avgUv > 0) {
            peakMw = max(peakMw, -b.minUa * b.avgUv / 1_000_000_000.0)
        }
    }

    fun finish(ongoing: Boolean) = ChargeSession(
        startMs = startMs,
        endMs = endMs,
        startPct = startPct,
        endPct = endPct,
        addedMah = addedMah,
        peakMw = peakMw,
        durMs = durMs,
        ongoing = ongoing,
    )
}

/** Charge sessions from contiguous buckets with net current into the battery. */
internal fun chargeSessions(buckets: List<PowerBucket>): List<ChargeSession> {
    val sorted = buckets.sortedBy { it.tMs }
    val out = ArrayList<ChargeSession>()
    var cur: SessionAcc? = null
    var lastWasCharging = false
    for (b in sorted) {
        val charging = b.avgUa < -20_000 && b.avgUv > 0
        if (!charging) {
            cur?.let { out += it.finish(ongoing = false) }
            cur = null
            lastWasCharging = false
            continue
        }
        val prevEnd = cur?.endMs
        if (cur != null && prevEnd != null && b.tMs - prevEnd > 3 * 60_000) {
            out += cur.finish(ongoing = false)
            cur = null
        }
        val acc = cur ?: SessionAcc().also { cur = it }
        acc.add(b)
        lastWasCharging = true
    }
    cur?.let { out += it.finish(ongoing = lastWasCharging) }
    return out
}

internal fun latestChargeSession(buckets: List<PowerBucket>): ChargeSession? =
    chargeSessions(buckets).lastOrNull()

internal fun peakPowerMw(p: PowerPeak?): Double? {
    val peak = p ?: return null
    if (peak.uv <= 0) return null
    return abs(peak.ua).toDouble() * peak.uv.toDouble() / 1_000_000_000.0
}
