package com.suryaprofiler.dynamic

import android.util.Log
import org.json.JSONObject
import java.io.File

/** Atomic config load/write/quarantine helpers (file IO only). */
internal fun loadConfigStrict(file: File): Result<JSONObject?> {
    if (!file.exists()) return Result.success(null)
    return runCatching { JSONObject(file.readText()) }
}

internal fun writeConfigAtomic(file: File, body: String): Result<Unit> = runCatching {
    val tmp = File(file.parentFile, "${file.name}.tmp")
    tmp.writeText(body)
    if (!tmp.renameTo(file)) {
        tmp.delete()
        throw IllegalStateException("atomic rename failed")
    }
}

internal fun quarantineCorrupt(file: File) {
    runCatching {
        val backup = File(file.parentFile, "${DynamicProfileConfig.FILE}.corrupt")
        backup.delete()
        file.renameTo(backup)
    }.onFailure { Log.w("SuryaProfiler", "config quarantine failed: $it") }
}
