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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.suryaprofiler.dynamic.DaemonLink
import com.suryaprofiler.protocol.DaemonCommands
import com.suryaprofiler.protocol.ReportSnapshot
import java.util.Locale

/**
 * Server-side efficiency digest over the persisted one-minute buckets:
 * screen-on vs screen-off energy, charging energy and the daily split.
 * The client-side aggregate cards cover attribution; this one is the
 * daemon's own arithmetic (energy from the time-weighted averages).
 */
@Composable
internal fun PowerDigestCard(digest: ReportSnapshot?) {
    SectionCard("Daily digest (daemon)") {
        if (digest == null) {
            Text(
                "Tap Refresh for the persisted-history digest.",
                style = MaterialTheme.typography.bodySmall,
            )
        } else {
            digest.avgWOn?.let { w ->
                Row(Modifier.fillMaxWidth()) {
                    Text(
                        "Screen-on average",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        String.format(Locale.US, "%.2f W", w),
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
            digest.avgWOff?.let { w ->
                Row(Modifier.fillMaxWidth()) {
                    Text(
                        "Screen-off average",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        String.format(Locale.US, "%.2f W", w),
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
            digest.peakW?.let { w ->
                Row(Modifier.fillMaxWidth()) {
                    Text(
                        "Peak",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        String.format(Locale.US, "%.2f W", w),
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
            digest.peakTempC?.let { t ->
                Row(Modifier.fillMaxWidth()) {
                    Text(
                        "Peak temp",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        String.format(Locale.US, "%.1f °C", t),
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
            Text(
                "Discharge energy is split by the screen state; charging is " +
                    "reported by magnitude only. Day keys are UTC.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp),
            )
            digest.days.takeLast(7).forEach { day ->
                Row(
                    Modifier.fillMaxWidth().padding(top = 3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(0.9f)) {
                        Text(day.day, style = MaterialTheme.typography.bodySmall)
                        Text(
                            "${fmtMin(day.onMin)} on · ${fmtMin(day.offMin)} off",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Column(Modifier.weight(1.1f)) {
                        Text(
                            String.format(
                                Locale.US,
                                "%.2f / %.2f Wh on·off",
                                day.onMwh / 1000.0,
                                day.offMwh / 1000.0,
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontFamily.Monospace,
                        )
                        if (day.chargeMwh > 0.0) {
                            Text(
                                String.format(Locale.US, "%.2f Wh in", day.chargeMwh / 1000.0),
                                style = MaterialTheme.typography.labelSmall,
                                fontFamily = FontFamily.Monospace,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.End,
        ) {
            TextButton(onClick = {
                DaemonLink.send(DaemonCommands.insight(DaemonCommands.INSIGHT_REPORT))
            }) { Text("Refresh") }
        }
    }
}

private fun fmtMin(minutes: Long): String =
    if (minutes >= 60) "${minutes / 60} h ${minutes % 60} m" else "$minutes m"
