package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.suryaprofiler.dynamic.AlertEvent
import com.suryaprofiler.protocol.BatteryHealthSnapshot
import com.suryaprofiler.protocol.CpufreqSnapshot
import com.suryaprofiler.protocol.CpuNowSnapshot
import com.suryaprofiler.protocol.PolicyResidency
import com.suryaprofiler.protocol.TopDrainSnapshot
import com.suryaprofiler.protocol.UidSnapshot
import com.suryaprofiler.protocol.WakeupsSnapshot
import java.util.Locale

/** Buttons for the on-demand read-only jobs. */
@Composable
internal fun InsightActionsCard(
    onWakeups: () -> Unit,
    onMark: () -> Unit,
    onTopDrain: () -> Unit,
    onCpuNow: () -> Unit,
    onCpufreq: () -> Unit,
    onUid: () -> Unit,
    onBattery: () -> Unit,
) {
    SectionCard("Insight (read-only)") {
        Text(
            "On-demand reads: kernel wake sources, dumpsys batterystats, /proc CPU use " +
                "and dumpsys battery. Nothing is written.",
            style = MaterialTheme.typography.bodySmall,
        )
        Row(
            Modifier.fillMaxWidth().padding(top = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            TextButton(onClick = onWakeups) { Text("Wake") }
            TextButton(onClick = onMark) { Text("Mark") }
            TextButton(onClick = onTopDrain) { Text("Drain") }
        }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            TextButton(onClick = onCpuNow) { Text("CPU") }
            TextButton(onClick = onCpufreq) { Text("Freq") }
            TextButton(onClick = onUid) { Text("UID") }
            TextButton(onClick = onBattery) { Text("Battery") }
        }
    }
}

@Composable
internal fun WakeupsCard(snapshot: WakeupsSnapshot?) {
    SectionCard("Wake sources") {
        if (snapshot == null) {
            Text("Tap Wake to read the kernel counters.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        if (snapshot.source == "none") {
            Text("No wakeup counters on this kernel.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        Text(
            "${snapshot.base} · ${fmtSpan(snapshot.ageS)}" +
                (snapshot.awakeMs?.let { " · awake ${fmtMillis(it)}" } ?: ""),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        snapshot.rows.take(12).forEach { row ->
            Row(Modifier.fillMaxWidth().padding(top = 3.dp)) {
                Text(row.name, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                Text(
                    "${fmtMillis(row.awakeMs)} · ${row.wakeups}×",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

@Composable
internal fun TopDrainCard(snapshot: TopDrainSnapshot?) {
    SectionCard("Top battery use") {
        if (snapshot == null) {
            Text("Tap Drain to read dumpsys batterystats.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        if (snapshot.source == "none") {
            Text("No power or wake-lock section on this build.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        Text(
            "${snapshot.source} · ${snapshot.unit} · total ${fmtNum(snapshot.total)}" +
                (snapshot.since?.let { " · $it" } ?: ""),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        snapshot.rows.take(12).forEach { row ->
            Row(Modifier.fillMaxWidth().padding(top = 3.dp)) {
                Text(row.label, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                Text(
                    "${fmtNum(row.value)} ${snapshot.unit} · ${fmtNum(row.sharePct)}%",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

@Composable
internal fun CpuNowCard(snapshot: CpuNowSnapshot?) {
    SectionCard("CPU use now") {
        if (snapshot == null) {
            Text("Tap CPU for a 2 s sample.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        Text(
            "sampled ${snapshot.elapsedMs} ms · share of one core",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (snapshot.rows.isEmpty()) {
            Text("No busy process in the window.", style = MaterialTheme.typography.bodySmall)
        }
        snapshot.rows.take(12).forEach { row ->
            Row(Modifier.fillMaxWidth().padding(top = 3.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(row.name, style = MaterialTheme.typography.bodySmall)
                    Text(
                        "pid ${row.pid}" + (row.uid?.let { " · uid $it" } ?: ""),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(
                    "${fmtNum(row.cpuPct)}%",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

@Composable
internal fun CpufreqCard(snapshot: CpufreqSnapshot?) {
    SectionCard("CPU frequency residency") {
        if (snapshot == null) {
            Text("Tap Freq to read time_in_state.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        Text(
            "Share of time since boot. A low at-floor share means the CPU is " +
                "not reaching the profile floor.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        PolicyRows("little", snapshot.little)
        PolicyRows("big", snapshot.big)
    }
}

@Composable
private fun PolicyRows(label: String, p: PolicyResidency?) {
    if (p == null) return
    Row(Modifier.fillMaxWidth().padding(top = 6.dp)) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
        Text(
            "floor ${fmtKhz(p.liveMinKhz)} · at floor ${fmtNum(p.atFloorPct)}%",
            style = MaterialTheme.typography.bodySmall,
            fontFamily = FontFamily.Monospace,
        )
    }
    Text(
        "lowest ${fmtKhz(p.lowestKhz)} · now ${fmtKhz(p.currentKhz)}",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    p.states.forEach { s ->
        Row(Modifier.fillMaxWidth().padding(top = 1.dp)) {
            Text(fmtKhz(s.khz), Modifier.weight(1f), style = MaterialTheme.typography.labelSmall)
            Text(
                "${fmtNum(s.pct)}%",
                style = MaterialTheme.typography.labelSmall,
                fontFamily = FontFamily.Monospace,
            )
        }
    }
}

@Composable
internal fun UidInsightCard(snapshot: UidSnapshot?) {
    SectionCard("Per-UID frequency residency") {
        if (snapshot == null) {
            Text("Tap UID to read /proc/uid_time_in_state.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        Text(
            "${snapshot.source} · time since boot; shared UIDs carry one of " +
                "their package names",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (snapshot.rows.isEmpty()) {
            Text("No residency rows on this kernel.", style = MaterialTheme.typography.bodySmall)
        }
        snapshot.rows.take(12).forEach { row ->
            Row(Modifier.fillMaxWidth().padding(top = 3.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(
                        row.pkg ?: "uid ${row.uid}",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Text(
                        "uid ${row.uid}" + " · ${fmtKhz(row.topKhz)} top",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(
                    "${fmtNum(row.topPct)}% · ${row.bigTicks / 1000}k ticks big",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

private fun fmtKhz(khz: Int?): String =
    if (khz == null) "—" else String.format(Locale.US, "%.1f GHz", khz / 1_000_000.0)

@Composable
internal fun BatteryHealthCard(snapshot: BatteryHealthSnapshot?) {
    SectionCard("Battery health") {
        if (snapshot == null) {
            Text("Tap Battery to read dumpsys battery.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        KV("Health", snapshot.health ?: "—")
        KV("Level", snapshot.level?.let { "$it%" } ?: "—")
        KV("Temperature", snapshot.tempC?.let { String.format(Locale.US, "%.1f °C", it) } ?: "—")
        KV("Voltage", snapshot.voltageV?.let { String.format(Locale.US, "%.3f V", it) } ?: "—")
        KV("Charge counter", snapshot.chargeCounterUah?.let { "${it / 1000} mAh" } ?: "—")
        KV("Cycles", snapshot.cycleCount?.toString() ?: "—")
        KV("Technology", snapshot.technology ?: "—")
    }
}

@Composable
internal fun AlertsCard(alerts: List<AlertEvent>) {
    SectionCard("Recent alerts") {
        if (alerts.isEmpty()) {
            Text("No temperature or drain alert yet.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        alerts.takeLast(8).reversed().forEach { a ->
            Column(Modifier.fillMaxWidth().padding(top = 4.dp)) {
                Text(a.title, style = MaterialTheme.typography.bodySmall)
                Text(
                    a.body,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 1.dp),
                )
            }
        }
    }
}

private fun fmtSpan(seconds: Long): String {
    if (seconds < 60) return "${seconds}s"
    if (seconds < 3600) return "${seconds / 60}m"
    return "${seconds / 3600}h ${(seconds % 3600) / 60}m"
}

private fun fmtMillis(ms: Long): String {
    if (ms < 1000) return "${ms}ms"
    val s = ms / 1000
    if (s < 60) return "${s}s"
    if (s < 3600) return "${s / 60}m"
    return "${s / 3600}h ${(s % 3600) / 60}m"
}

private fun fmtNum(v: Double): String =
    if (v >= 100 || v == v.toLong().toDouble()) v.toLong().toString()
    else String.format(Locale.US, "%.1f", v)
