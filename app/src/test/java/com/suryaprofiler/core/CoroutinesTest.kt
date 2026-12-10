package com.suryaprofiler.core

import kotlin.coroutines.cancellation.CancellationException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class CoroutinesTest {

    @Test
    fun successIsCaptured() {
        val result = runCatchingSuspend { 7 }
        assertEquals(7, result.getOrNull())
    }

    @Test
    fun regularExceptionsAreCapturedAsFailure() {
        val result = runCatchingSuspend<Int> { error("boom") }
        assertNull(result.getOrNull())
        assertTrue(result.exceptionOrNull() is IllegalStateException)
    }

    @Test
    fun cancellationPropagatesInsteadOfBeingReportedAsFailure() {
        // A cancelled Service OFF must not be reported as a failed restore:
        // the coordinator would abort and re-enable the service (the
        // fail-closed design inverted), while the CLI restore keeps running.
        try {
            runCatchingSuspend<Int> { throw CancellationException("scope cancelled") }
            fail("CancellationException must propagate")
        } catch (ce: CancellationException) {
            assertEquals("scope cancelled", ce.message)
        }
    }
}
