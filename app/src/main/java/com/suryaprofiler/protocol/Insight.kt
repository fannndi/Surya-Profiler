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
