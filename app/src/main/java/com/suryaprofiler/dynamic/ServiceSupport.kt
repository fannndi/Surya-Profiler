package com.suryaprofiler.dynamic

import android.app.NotificationManager
import android.util.Log
import com.suryaprofiler.core.ProfileLabels
import com.suryaprofiler.protocol.DaemonCommands

/** Screen/keyguard forwarding and the Service-OFF restore wrapper. */
internal fun DynamicProfileService.sendScreen() {
    val on = reader.screenOn
    val locked = reader.keyguardLocked
    if (on == lastScreen && locked == lastLocked) return
    lastScreen = on
    lastLocked = locked
    client?.send(DaemonCommands.screen(on, locked))
}

internal suspend fun DynamicProfileService.restoreThenStop() {
    val coordinator = ServiceOffCoordinator(
        begin = { config.beginServiceOff() },
        abort = { config.abortServiceOff() },
        confirm = { config.confirmServiceOff() },
        clearSessionFlag = { if (config.rndInputSuspend) config.rndInputSuspend = false },
        restore = { StockRestore.restore() },
    )
    when (val outcome = coordinator.run { !cancelOff }) {
        is ServiceOffCoordinator.Outcome.Success -> {
            DynamicProfileState.appliedProfile.value = null
            stopSelf()
        }
        ServiceOffCoordinator.Outcome.Refused -> {
            stopping = false
            Log.w("SuryaProfiler", "stop: could not persist restore_pending; keeping service alive")
        }
        ServiceOffCoordinator.Outcome.Cancelled -> {
            stopping = false
            cancelOff = false
        }
        is ServiceOffCoordinator.Outcome.RestoreFailed -> {
            stopping = false
            Log.w("SuryaProfiler", "stop: stock restore not confirmed; keeping service alive")
        }
        is ServiceOffCoordinator.Outcome.ConfirmFailed -> {
            config.abortServiceOff()
            stopping = false
            Log.w("SuryaProfiler", "stop: could not clear restore_pending; keeping service alive")
        }
    }
}

internal fun DynamicProfileService.updateServiceNotification(profileId: String, reason: String) {
    val key = profileId to reason
    if (lastNotified == key) return
    lastNotified = key
    getSystemService(NotificationManager::class.java).notify(
        DaemonNotifications.NOTIF_ID,
        DaemonNotifications.buildServiceNotification(
            this,
            "active · ${ProfileLabels.of(profileId)} · $reason",
        ),
    )
    ServiceTile.refresh(this)
}
