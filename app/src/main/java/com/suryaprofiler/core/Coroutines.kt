package com.suryaprofiler.core

import kotlin.coroutines.cancellation.CancellationException

/**
 * `runCatching` for suspend callers that must not swallow a
 * [CancellationException].
 *
 * `runCatching` catches every Throwable subclass, so a cancelled coroutine
 * (service destroyed -> scope cancel) is reported as a failure. For the
 * Service OFF restore that inverts the fail-closed design: the coordinator
 * would abort and flip `enabled=true` while the CLI restore may still be
 * running. Rethrowing keeps `restore_pending=true`, which the next launch
 * retries (HomeViewModel refresh).
 */
inline fun <T> runCatchingSuspend(block: () -> T): Result<T> =
    try {
        Result.success(block())
    } catch (ce: CancellationException) {
        throw ce
    } catch (e: Exception) {
        Result.failure(e)
    }
