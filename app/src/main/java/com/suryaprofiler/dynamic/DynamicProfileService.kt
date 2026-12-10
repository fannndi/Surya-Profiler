package com.suryaprofiler.dynamic

import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.content.ContextCompat
import com.suryaprofiler.core.ProfileLabels
import com.suryaprofiler.protocol.DaemonCommands
import com.suryaprofiler.protocol.HealsInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * Foreground service: Android lifecycle shell around the Rust daemon.
 *
 * Responsibility: FGS + notification, spawn/restart the daemon, forward
 * Android-only signals (screen, keyguard) as commands, relay daemon events
 * into [DynamicProfileState] + notifications.
 * Non-goals: any decision or tuning logic (all in the Rust daemon).
 */
class DynamicProfileService : Service() {
    companion object {
        private const val TAG = "SuryaProfiler"
        private const val SUPERVISE_MS = 3_000L
        private const val RESTART_BACKOFF_MS = 10_000L

        const val ACTION_START = "com.suryaprofiler.action.START"
        const val ACTION_STOP = "com.suryaprofiler.action.STOP"

        fun start(context: Context): Boolean {
            val i = Intent(context, DynamicProfileService::class.java).setAction(ACTION_START)
            return try {
                if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(i)
                else context.startService(i)
                true
            } catch (e: Exception) {
                // Android 12: background FGS starts can be rejected. The UI
                // path starts from an Activity; boot/automation callers must
                // tolerate this instead of crashing the process.
                Log.w(TAG, "service start failed: $e")
                false
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, DynamicProfileService::class.java))
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    /**
     * Serial queue for daemon sends. The receiver's screen/user_present
     * writes block on the daemon's stdin pipe; on the main thread a full
     * pipe (daemon busy in its exit restore) would ANR the app. One thread,
     * in arrival order: screen off -> on -> user_present must stay ordered.
     */
    private val sendQueue = Dispatchers.Default.limitedParallelism(1)
    private val router by lazy { DaemonEventRouter(this) { p, r -> updateServiceNotification(p, r) } }
    internal lateinit var config: DynamicProfileConfig
    internal lateinit var reader: DeviceContextReader
    @Volatile internal var client: DaemonClient? = null
    /** Client spawned by a `startClient` that has not been published yet. */
    @Volatile private var pendingClient: DaemonClient? = null
    @Volatile private var destroyed = false
    private val starting = java.util.concurrent.atomic.AtomicBoolean(false)
    @Volatile internal var stopping = false
    /** A START arrived while an OFF restore was in flight. */
    @Volatile internal var cancelOff = false
    @Volatile private var acceptingEvents = true
    @Volatile private var lastClientStart = 0L
    @Volatile private var clientGeneration = 0
    @Volatile internal var lastScreen: Boolean? = null
    @Volatile internal var lastLocked: Boolean? = null
    @Volatile internal var lastNotified: Pair<String, String>? = null
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            Log.d(TAG, "receiver: ${intent.action}")
            when (intent.action) {
                Intent.ACTION_SCREEN_OFF -> scope.launch(sendQueue) { sendScreen() }
                Intent.ACTION_SCREEN_ON -> scope.launch(sendQueue) { sendScreen() }
                Intent.ACTION_USER_PRESENT -> {
                    // keyguard dismissed: keep the reconcile dedupe in sync
                    // so the supervisor does not re-send screen and re-peek
                    lastScreen = true
                    lastLocked = false
                    scope.launch(sendQueue) { client?.send(DaemonCommands.userPresent()) }
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        config = DynamicProfileConfig.get(this)
        reader = DeviceContextReader(this)
        DaemonNotifications.createChannels(this)
        startForeground(
            DaemonNotifications.NOTIF_ID,
            DaemonNotifications.buildServiceNotification(this, "starting…"),
        )
        // A sticky restart after a crash mid-OFF must not resurrect the FGS
        // while the user has the service disabled. Start foreground first so
        // Android's 5 s contract is satisfied, then stop cleanly.
        if (!config.enabled) {
            Log.i(TAG, "service created while disabled; stopping")
            if (config.restorePending) {
                // Best effort on a sticky restart; a normal app launch and
                // the boot receiver also retry this path.
                Thread {
                    val report = kotlinx.coroutines.runBlocking {
                        runCatching { StockRestore.restore() }.getOrNull()
                    }
                    if (report?.ok == true) config.confirmServiceOff()
                }.start()
            }
            stopSelf()
            return
        }
        DynamicProfileState.running.value = true
        DaemonLink.client = null

        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_USER_PRESENT)
        }
        ContextCompat.registerReceiver(this, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)

        scope.launch(Dispatchers.IO) { startClient() }
        startSupervisor()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            // "Turn off" from the tile/notification: restore stock through
            // the daemon (or the CLI), verify, then stop.
            if (stopping) return START_NOT_STICKY
            stopping = true
            cancelOff = false
            scope.launch { restoreThenStop() }
            return START_NOT_STICKY
        }
        if (stopping) {
            if (intent?.action == ACTION_START) {
                // The user re-enabled while the OFF restore is running: the
                // coordinator checks this flag after the restore and aborts
                // the OFF instead of overwriting the user's choice.
                cancelOff = true
                Log.i(TAG, "START received during Service OFF; will cancel")
            } else {
                Log.i(TAG, "START ignored: Service OFF is in progress")
            }
            return START_NOT_STICKY
        }
        return START_STICKY
    }
    override fun onDestroy() {
        // Stop accepting output before the reader gets a chance to deliver a
        // buffered event into the state flows after the service is gone.
        acceptingEvents = false
        destroyed = true
        runCatching { unregisterReceiver(receiver) }
        DaemonLink.client = null
        pendingClient?.stop()
        pendingClient = null
        client?.stop()
        client = null
        scope.cancel()
        DynamicProfileState.running.value = false
        DynamicProfileState.setDaemonConnected(false)
        DynamicProfileState.reason.value = null
        DynamicProfileState.appliedProfile.value = null
        DynamicProfileState.daemonError.value = null
        DynamicProfileState.diag.value = null // no stale telemetry after stop
        DynamicProfileState.env.value = null
        DynamicProfileState.resetPower()
        DynamicProfileState.stats.value = emptyList()
        DynamicProfileState.heals.value = HealsInfo()
        DynamicProfileState.clearLogs()
        ServiceTile.refresh(this)
        super.onDestroy()
    }
    override fun onBind(intent: Intent?): IBinder? = null

    // --- daemon lifecycle ---------------------------------------------------

    private fun startClient() {
        // Single-flight: the supervisor tick and onCreate must not spawn two
        // `su` daemons while a slow APatch grant is still pending.
        if (destroyed) return
        if (!starting.compareAndSet(false, true)) return
        try {
            lastClientStart = System.currentTimeMillis()
            // A failed liveness check can leave the previous child winding
            // down; wait for its exit restore before the PID lock allows a
            // replacement daemon.
            client?.stopAndWait()
            client = null
            DynamicProfileState.setDaemonConnected(false)
            val gen = clientGeneration + 1
            val c = DaemonClient(
                configPath = daemonConfigPath(this),
                onEvent = { ev -> handleEvent(ev) },
                onExit = {
                    // An old reader can deliver its EOF after a replacement
                    // client is already connected; only the current
                    // generation may clear the connection state.
                    if (gen == clientGeneration) {
                        lastClientStart = System.currentTimeMillis()
                        DynamicProfileState.setDaemonConnected(false)
                        Log.w(TAG, "daemon exited")
                    }
                },
                onLog = { line -> DynamicProfileState.pushLog(line) },
            )
            pendingClient = c
            if (!c.start()) {
                pendingClient = null
                Log.w(TAG, "daemon start failed (root?)")
                return
            }
            c.send(DaemonCommands.hello())
            if (!c.awaitHello(5_000)) {
                pendingClient = null
                Log.w(TAG, "daemon did not answer hello; discarding")
                c.stop()
                lastClientStart = System.currentTimeMillis()
                return
            }
            // onDestroy may have run while the blocking su/hello was in
            // flight; it only saw `pendingClient`, and `scope.cancel()`
            // cannot interrupt a blocking startClient. Stop the fresh daemon
            // instead of leaving it without an FGS.
            if (destroyed || !scope.isActive) {
                pendingClient = null
                c.stop()
                return
            }
            client = c
            pendingClient = null
            clientGeneration = gen
            DaemonLink.client = c
            DynamicProfileState.setDaemonConnected(true)
            // seed the diagnostics screen (on-demand, cheap)
            c.send(DaemonCommands.diag())
            c.send(DaemonCommands.stats())
            // force the full context on every (re)start: the dedupe state
            // belongs to the previous daemon instance
            lastScreen = null
            lastLocked = null
            lastNotified = null
            sendScreen()
        } finally {
            starting.set(false)
        }
    }

    /**
     * 3 s supervisor: screen/keyguard reconcile (MIUI sometimes drops the
     * broadcasts) + daemon restart with backoff.
     */
    private fun startSupervisor() {
        scope.launch {
            while (isActive) {
                delay(SUPERVISE_MS)
                sendScreen()
                val alive = client?.isAlive == true
                if (!alive && !starting.get()) {
                    val now = System.currentTimeMillis()
                    if (now - lastClientStart > RESTART_BACKOFF_MS) {
                        Log.w(TAG, "daemon down — restarting")
                        startClient()
                    }
                }
            }
        }
    }

    /** Forwards the screen/keyguard state only when it changed. */
    private fun handleEvent(ev: JSONObject) {
        if (!acceptingEvents) return
        router.handle(ev)
    }

}
