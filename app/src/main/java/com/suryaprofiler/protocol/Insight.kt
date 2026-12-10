package com.suryaprofiler.protocol

import org.json.JSONArray
import org.json.JSONObject

/**
 * Read-only battery/heat insight payloads. Parsing lives here so the wire
 * contract stays greppable; the daemon owns every value.
 */

data class WakeupRow(
    val name: String,
    val awakeMs: Long,
    val active: Long,
    val wakeups: Long,
    val preventMs: Long,
)

data class WakeupsSnapshot(
    val source: String,
    val base: String,
    val ageS: Long,
    val awakeMs: Long?,
    val rows: List<WakeupRow>,
)

data class DrainRow(
    val value: Double,
    val sharePct: Double,
    val kind: String,
    val label: String,
    val uid: String?,
)

data class TopDrainSnapshot(
    val source: String,
    val unit: String,
    val since: String?,
    val total: Double,
    val rows: List<DrainRow>,
)

data class CpuRow(
    val pid: Int,
    val uid: Int?,
    val name: String,
    val pkg: String?,
    val cpuPct: Double,
)

data class CpuNowSnapshot(
    val elapsedMs: Long,
    val rows: List<CpuRow>,
)

data class FreqState(
    val khz: Int,
    val ticks: Long,
    val pct: Double,
)

data class PolicyResidency(
    val policy: String,
    val lowestKhz: Int?,
    val liveMinKhz: Int?,
    val currentKhz: Int?,
    val atFloorPct: Double,
    val totalTicks: Long,
    val states: List<FreqState>,
)

data class CpufreqSnapshot(
    val little: PolicyResidency?,
    val big: PolicyResidency?,
)

/** One `/proc/uid_time_in_state` row (summary; per-freq detail stays CLI). */
data class UidRow(
    val uid: Long,
    val pkg: String?,
    val totalTicks: Long,
    val littleTicks: Long,
    val bigTicks: Long,
    val topKhz: Int,
    val topPct: Double,
)

data class UidSnapshot(
    val source: String,
    val littleFreqs: List<Int>,
    val bigFreqs: List<Int>,
    val rows: List<UidRow>,
)

data class BatteryHealthSnapshot(
    val healthCode: Int?,
    val health: String?,
    val level: Int?,
    val status: Int?,
    val tempC: Float?,
    val voltageV: Float?,
    val chargeCounterUah: Long?,
    val cycleCount: Int?,
    val technology: String?,
)

object InsightParse {

    fun wakeups(ev: JSONObject): WakeupsSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        val rows = s.optJSONArray("rows")?.let { arr -> rows(arr) } ?: emptyList()
        return WakeupsSnapshot(
            source = s.optString("source", "none"),
            base = s.optString("base", "boot"),
            ageS = s.optLong("age_s"),
            awakeMs = s.longOrNull("awake_ms"),
            rows = rows,
        )
    }

    private fun rows(arr: JSONArray): List<WakeupRow> = buildList {
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            add(
                WakeupRow(
                    name = o.optString("name", "?"),
                    awakeMs = o.optLong("awake_ms"),
                    active = o.optLong("active"),
                    wakeups = o.optLong("wakeups"),
                    preventMs = o.optLong("prevent_ms"),
                ),
            )
        }
    }

    fun topDrain(ev: JSONObject): TopDrainSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        val rows = s.optJSONArray("rows")?.let { arr ->
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(
                        DrainRow(
                            value = o.optDouble("value"),
                            sharePct = o.optDouble("share_pct"),
                            kind = o.optString("kind", "app"),
                            label = o.optString("label", "?"),
                            uid = o.strOrNull("uid"),
                        ),
                    )
                }
            }
        } ?: emptyList()
        return TopDrainSnapshot(
            source = s.optString("source", "none"),
            unit = s.optString("unit", "mAh"),
            since = s.strOrNull("since"),
            total = s.optDouble("total"),
            rows = rows,
        )
    }

    fun cpuNow(ev: JSONObject): CpuNowSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        val rows = s.optJSONArray("rows")?.let { arr ->
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(
                        CpuRow(
                            pid = o.optInt("pid"),
                            uid = o.intOrNull("uid"),
                            name = o.optString("name", "?"),
                            pkg = o.strOrNull("pkg"),
                            cpuPct = o.optDouble("cpu_pct"),
                        ),
                    )
                }
            }
        } ?: emptyList()
        return CpuNowSnapshot(
            elapsedMs = s.optLong("elapsed_ms"),
            rows = rows,
        )
    }

    fun cpufreq(ev: JSONObject): CpufreqSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        return CpufreqSnapshot(
            little = residency(s.optJSONObject("little")),
            big = residency(s.optJSONObject("big")),
        )
    }

    fun uid(ev: JSONObject): UidSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        val rows = s.optJSONArray("rows")?.let { arr ->
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(
                        UidRow(
                            uid = o.optLong("uid"),
                            pkg = o.strOrNull("package"),
                            totalTicks = o.optLong("total_ticks"),
                            littleTicks = o.optLong("little_ticks"),
                            bigTicks = o.optLong("big_ticks"),
                            topKhz = o.optInt("top_khz"),
                            topPct = o.optDouble("top_pct"),
                        ),
                    )
                }
            }
        } ?: emptyList()
        return UidSnapshot(
            source = s.optString("source", "/proc/uid_time_in_state"),
            littleFreqs = s.intList("little_freqs"),
            bigFreqs = s.intList("big_freqs"),
            rows = rows,
        )
    }

    private fun residency(o: JSONObject?): PolicyResidency? {
        if (o == null) return null
        val states = o.optJSONArray("states")?.let { arr ->
            buildList {
                for (i in 0 until arr.length()) {
                    val row = arr.optJSONObject(i) ?: continue
                    add(
                        FreqState(
                            khz = row.optInt("khz"),
                            ticks = row.optLong("ticks"),
                            pct = row.optDouble("pct"),
                        ),
                    )
                }
            }
        } ?: emptyList()
        return PolicyResidency(
            policy = o.optString("policy", "?"),
            lowestKhz = o.intOrNull("lowest_khz"),
            liveMinKhz = o.intOrNull("live_min_khz"),
            currentKhz = o.intOrNull("current_khz"),
            atFloorPct = o.optDouble("at_floor_pct"),
            totalTicks = o.optLong("total_ticks"),
            states = states,
        )
    }

    fun battery(ev: JSONObject): BatteryHealthSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        return BatteryHealthSnapshot(
            healthCode = s.intOrNull("health_code"),
            health = s.strOrNull("health"),
            level = s.intOrNull("level"),
            status = s.intOrNull("status"),
            tempC = s.floatOrNull("temp_c"),
            voltageV = s.floatOrNull("voltage_v"),
            chargeCounterUah = s.longOrNull("charge_counter_uah"),
            cycleCount = s.intOrNull("cycle_count"),
            technology = s.strOrNull("technology"),
        )
    }
}
