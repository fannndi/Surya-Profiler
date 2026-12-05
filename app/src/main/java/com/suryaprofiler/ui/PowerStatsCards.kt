package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.suryaprofiler.core.ProfileLabels
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.roundToLong

private val windows = listOf(3_600L to "1h", 21_600L to "6h", 86_400L to "24h")

@Composable
internal fun PowerHistoryCard(
    points: List<PowerPoint>,
    windowS: Long,
    onWindow: (Long) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    SectionCard("Power history") {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            windows.forEach { (s, label) ->
                FilterChip(
                    selected = windowS == s,
                    onClick = { onWindow(s) },
                    label = { Text(label) },
                )
            }
        }
        Spacer(Modifier.height(6.dp))
        if (points.isEmpty()) {
            Text(
                "Collecting power samples…",
                style = MaterialTheme.typography.bodySmall,
            )
        } else {
            PowerChart(points)
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (points.any { it.mw > 0 }) LegendDot(scheme.primary, "Usage")
                if (points.any { it.mw < 0 }) LegendDot(scheme.tertiary, "Charge")
                LegendDot(scheme.onSurface.copy(alpha = 0.18f), "Screen off")
            }
            Text(
                "Positive = usage · negative = charging (battery-side). " +
                    "One-minute buckets; short switches inside a minute average out.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun LegendDot(color: Color, label: String) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Surface(
            Modifier.size(8.dp),
            shape = CircleShape,
            color = color,
            content = {},
        )
        Spacer(Modifier.width(4.dp))
        Text(
            label,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun PowerProfileCard(stats: List<ProfilePowerStat>) {
    SectionCard("By profile") {
        if (stats.isEmpty()) {
            Text("No profile samples yet.", style = MaterialTheme.typography.bodySmall)
            return@SectionCard
        }
        stats.forEach { s ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    ProfileLabels.of(s.profile),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    formatPowerWithDirection(s.avgMw) + " · " + formatCurrent(s.avgUa.roundToLong()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.width(10.dp))
                Text(
                    fmtDuration(s.durMs / 1000),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Text(
            "Includes screen-off sleep buckets; averages are time-weighted.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun PowerAppsCard(stats: List<AppPowerStat>) {
    SectionCard("By app") {
        val usable = stats.filter { it.durMs >= 120_000 }
        if (usable.isEmpty()) {
            Text(
                "Apps appear after 2+ minutes in the foreground with the screen on.",
                style = MaterialTheme.typography.bodySmall,
            )
            return@SectionCard
        }
        usable.forEach { PowerAppRow(it) }
        Text(
            "Average battery power while the app was visible; it also includes " +
                "system work, so it is not app-only consumption.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Display labels for the daemon's stable scenario ids (read-only observer). */
internal object ScenarioLabels {
    fun of(id: String): String = when (id) {
        "sleep" -> "Sleep"
        "lock" -> "Lock screen"
        "split" -> "Split screen"
        "float" -> "Floating window"
        "game" -> "Gaming"
        "video" -> "Video"
        "short" -> "Short-form video"
        "nav" -> "Navigation"
        "browse" -> "Browsing"
        else -> "Screen on"
    }
}

@Composable
internal fun PowerScenariosCard(stats: List<ScenarioPowerStat>) {
    SectionCard("By scenario") {
        val usable = stats.filter { it.durMs >= 120_000 }
        if (usable.isEmpty()) {
            Text(
                "Scenarios appear after 2+ minutes of recorded usage (sleep " +
                    "counts too).",
                style = MaterialTheme.typography.bodySmall,
            )
            return@SectionCard
        }
        usable.forEach { s ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    ScenarioLabels.of(s.scenario),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    formatPowerWithDirection(s.avgMw) + " · " + formatCurrent(s.avgUa.roundToLong()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.width(10.dp))
                Text(
                    fmtDuration(s.durMs / 1000),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Text(
            "Labels come from the read-only observer: media playback, split/" +
                "floating windows, MIUI's own thermal scenario and screen " +
                "state. No scenario takes tuning away from MIUI.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Completed screen-off periods, derived from the existing power buckets. */
@Composable
internal fun ScreenOffDrainCard(drains: List<ScreenOffDrain>) {
    SectionCard("Screen-off drain") {
        if (drains.isEmpty()) {
            Text(
                "No completed screen-off period of 30 minutes or more yet.",
                style = MaterialTheme.typography.bodySmall,
            )
            return@SectionCard
        }
        val fmt = remember { SimpleDateFormat("HH:mm", Locale.getDefault()) }
        drains.takeLast(4).reversed().forEach { d ->
            Row(Modifier.fillMaxWidth().padding(vertical = 3.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(
                        "${fmt.format(Date(d.startMs))}–${fmt.format(Date(d.endMs))}",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text(
                        "${d.pctStart}% → ${d.pctEnd}% · ${fmtDuration(d.minutes * 60)}" +
                            if (d.ongoing) " · ongoing" else "",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(
                    "%.2f %%/h".format(Locale.US, d.ratePerHour),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Text(
            "Derived from one-minute buckets; a charging transition or a " +
                "missing percentage suppresses a period.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}


