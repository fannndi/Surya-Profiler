package com.suryaprofiler.protocol

import org.json.JSONArray
import org.json.JSONObject

/** One UTC day of the efficiency digest. */
data class ReportDay(
    val day: String,
    val onMwh: Double,
    val offMwh: Double,
    val chargeMwh: Double,
    val onMin: Long,
    val offMin: Long,
    val avgTempC: Float?,
    val maxTempC: Float?,
)

/** Energy + represented time for one profile or package. */
data class ReportUse(
    val key: String,
    val mwh: Double,
    val min: Long,
)

data class ReportSnapshot(
    val windowS: Long,
    val onMwh: Double,
    val offMwh: Double,
    val chargeMwh: Double,
    val onMin: Long,
    val offMin: Long,
    val avgWOn: Double?,
    val avgWOff: Double?,
    val peakW: Double?,
    val peakTempC: Float?,
    val days: List<ReportDay>,
    val byProfile: List<ReportUse>,
    val byPackage: List<ReportUse>,
)

/** Parser for the on-demand `report` insight event (efficiency digest). */
object ReportParse {

    fun report(ev: JSONObject): ReportSnapshot? {
        val s = ev.optJSONObject("snapshot") ?: return null
        return ReportSnapshot(
            windowS = s.optLong("window_s"),
            onMwh = s.optDouble("on_mwh", 0.0),
            offMwh = s.optDouble("off_mwh", 0.0),
            chargeMwh = s.optDouble("charge_mwh", 0.0),
            onMin = s.optLong("on_min"),
            offMin = s.optLong("off_min"),
            avgWOn = s.doubleOrNull("avg_w_on"),
            avgWOff = s.doubleOrNull("avg_w_off"),
            peakW = s.doubleOrNull("peak_w"),
            peakTempC = s.floatOrNull("peak_temp_c"),
            days = s.optJSONArray("days")?.let { days(it) } ?: emptyList(),
            byProfile = s.optJSONArray("by_profile")?.let { useRows(it) } ?: emptyList(),
            byPackage = s.optJSONArray("by_package")?.let { useRows(it) } ?: emptyList(),
        )
    }

    private fun days(arr: JSONArray): List<ReportDay> = buildList {
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            add(
                ReportDay(
                    day = o.optString("day", "?"),
                    onMwh = o.optDouble("on_mwh", 0.0),
                    offMwh = o.optDouble("off_mwh", 0.0),
                    chargeMwh = o.optDouble("charge_mwh", 0.0),
                    onMin = o.optLong("on_min"),
                    offMin = o.optLong("off_min"),
                    avgTempC = o.floatOrNull("avg_temp_c"),
                    maxTempC = o.floatOrNull("max_temp_c"),
                ),
            )
        }
    }

    private fun useRows(arr: JSONArray): List<ReportUse> = buildList {
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            add(
                ReportUse(
                    key = o.optString("key", "?"),
                    mwh = o.optDouble("mwh", 0.0),
                    min = o.optLong("min"),
                ),
            )
        }
    }
}
