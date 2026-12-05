package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.suryaprofiler.core.PrivacyStatus

/** Settings card for the framework system-mod and the dev-options spoof. */
@Composable
fun PrivacyCard(
    privacy: PrivacyStatus?,
    privacyBusy: Boolean,
    privacyError: String?,
    hideDevOptions: Boolean,
    devHideApps: Set<String>,
    onPrivacyInstall: () -> Unit,
    onPrivacyRemove: () -> Unit,
    onPrivacyApply: () -> Unit,
    onPrivacyUnapply: () -> Unit,
    onPrivacyReboot: () -> Unit,
    onHideDevOptions: (Boolean) -> Unit,
    onDevHideApps: (Set<String>) -> Unit,
) {
    var showDevApps by remember { mutableStateOf(false) }
    var confirmReboot by remember { mutableStateOf(false) }
    var confirmApply by remember { mutableStateOf(false) }

    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Privacy & anti-detection", style = MaterialTheme.typography.titleMedium)
            Text(
                "System mod: a patched framework copy is bind-mounted from /data. " +
                    "The ROM file is never modified; one reboot or soft restart applies it.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text("Screenshots in secure apps", style = MaterialTheme.typography.bodyMedium)
            Text(
                privacy?.headline ?: "Checking…",
                style = MaterialTheme.typography.labelSmall,
                color = when {
                    privacy?.active == true -> MaterialTheme.colorScheme.primary
                    privacy?.pendingReboot == true -> MaterialTheme.colorScheme.tertiary
                    privacy?.reason != null -> MaterialTheme.colorScheme.error
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
            privacy?.reason?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            privacyError?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                when {
                    privacyBusy -> Text("Working…", style = MaterialTheme.typography.labelMedium)
                    privacy == null -> {
                        Text("Checking…", style = MaterialTheme.typography.labelMedium)
                    }
                    !privacy.installed && !privacy.active -> {
                        Button(onClick = onPrivacyInstall) { Text("Enable") }
                    }
                    privacy.installed && privacy.active -> {
                        Button(onClick = onPrivacyRemove) { Text("Disable") }
                        TextButton(onClick = onPrivacyUnapply) { Text("Restore now") }
                    }
                    privacy.installed && privacy.supported && privacy.reason == null -> {
                        Button(onClick = { confirmApply = true }) { Text("Apply now") }
                        TextButton(onClick = { confirmReboot = true }) { Text("Reboot") }
                        TextButton(onClick = onPrivacyRemove) { Text("Remove") }
                    }
                    privacy.installed -> {
                        // A ROM update invalidated the pinned hashes. Mounting
                        // the old patched jars over the new framework can
                        // soft-bootloop the device; only removal/reboot is safe.
                        Text(
                            "This build is not supported. Remove the mod or reboot " +
                                "to stay stock, then reinstall after a matching ROM.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                        TextButton(onClick = { confirmReboot = true }) { Text("Reboot") }
                        TextButton(onClick = onPrivacyRemove) { Text("Remove") }
                    }
                    privacy.active -> {
                        Button(onClick = onPrivacyUnapply) { Text("Restore now") }
                        TextButton(onClick = { confirmReboot = true }) { Text("Reboot") }
                    }
                    else -> {
                        Button(onClick = onPrivacyInstall) { Text("Enable") }
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Hide developer options", style = MaterialTheme.typography.bodyMedium)
                    Text(
                        "Selected apps read Developer options / USB debugging as off " +
                            "while in front. Requires the service ON; restored on leave " +
                            "and Service OFF.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(checked = hideDevOptions, onCheckedChange = onHideDevOptions)
            }
            TextButton(onClick = { showDevApps = true }) {
                Text("Choose apps (${devHideApps.size})")
            }
        }
    }

    if (showDevApps) {
        PrivacyAppsDialog(
            selected = devHideApps,
            onDismiss = { showDevApps = false },
            onConfirm = onDevHideApps,
        )
    }
    if (confirmApply) {
        AlertDialog(
            onDismissRequest = { confirmApply = false },
            title = { Text("Apply privacy mod now?") },
            text = {
                Text(
                    "This bind-mounts the patched framework jars and restarts zygote. " +
                        "Every app is closed, including this one, and the screen may " +
                        "flash. A reboot does the same without the abrupt restart.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmApply = false
                    onPrivacyApply()
                }) { Text("Apply now") }
            },
            dismissButton = {
                TextButton(onClick = { confirmApply = false }) { Text("Cancel") }
            },
        )
    }
    if (confirmReboot) {
        AlertDialog(
            onDismissRequest = { confirmReboot = false },
            title = { Text("Reboot now?") },
            text = {
                Text("The device will restart to apply or restore the framework patch.")
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmReboot = false
                    onPrivacyReboot()
                }) { Text("Reboot") }
            },
            dismissButton = {
                TextButton(onClick = { confirmReboot = false }) { Text("Cancel") }
            },
        )
    }
}
