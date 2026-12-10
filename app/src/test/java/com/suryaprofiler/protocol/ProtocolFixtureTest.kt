package com.suryaprofiler.protocol

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Cross-language wire contract: parses the SAME golden files the Rust
 * `protocol_fixtures` test checks in (`core/tests/fixtures/protocol/`).
 * A wire change fails BOTH sides in the same commit instead of drifting
 * past the parser as a silent `Unknown` event.
 */
class ProtocolFixtureTest {

    /** Fixture dir relative to the app module's test working dir. */
    private fun fixtureDir(): File =
        listOf(
            File("../core/tests/fixtures/protocol"),
            File("core/tests/fixtures/protocol"),
        ).first { it.isDirectory }

    private fun event(name: String) =
        DaemonEvent.parse(JSONObject(fixtureDir().resolve("$name.json").readText().trim()))

    @Test
    fun everyRustFixtureParsesIntoATypedEvent() {
        val dir = fixtureDir()
        val names = dir.listFiles { f -> f.name.endsWith(".json") }!!
            .map { it.name.removeSuffix(".json") }.sorted()
        assertTrue("no fixtures found under ${dir.path}", names.isNotEmpty())
        for (name in names) {
            val parsed = event(name)
            assertTrue(
                "$name.json parsed as Unknown (${dir.resolve("$name.json").readText()})",
                parsed !is DaemonEvent.Unknown,
            )
        }
    }

    @Test
    fun helloCarriesVersionAndPid() {
        val e = event("hello")
        assertTrue(e is DaemonEvent.Hello)
        assertEquals(4, (e as DaemonEvent.Hello).version)
        assertEquals(4242, e.pid)
    }

    @Test
    fun appliedCarriesProfileReasonAndCounters() {
        val e = event("applied") as DaemonEvent.Applied
        assertEquals("game", e.profile)
        assertEquals("app", e.reason)
        assertEquals("com.example.game", e.srcPkg)
        assertEquals(true, e.ok)
        assertEquals(3, e.wrote)
    }

    @Test
    fun stateCarriesScenarioAndSecondWindow() {
        val e = event("state") as DaemonEvent.State
        assertEquals("game", e.state.active)
        assertEquals("app", e.state.reason)
        assertEquals("game", e.state.scenario)
        assertEquals("com.other", e.state.secondWindow)
    }

    @Test
    fun restoredCarriesThePerSurfaceReleaseFlags() {
        val e = event("restored") as DaemonEvent.Restored
        assertEquals(true, e.ok)
        assertEquals(13, e.wrote)
        assertEquals(true, e.saverOk)
        assertEquals(true, e.inputSuspendOk)
        assertEquals(true, e.thermalOk)
        assertEquals(true, e.affinityOk)
    }

    @Test
    fun errorAndAlertCarryTheirText() {
        val err = event("error") as DaemonEvent.Error
        assertEquals("base game saved; applies after screen off ends", err.msg)
        val alert = event("alert") as DaemonEvent.Alert
        assertEquals("temp", alert.kind)
        assertEquals(true, alert.notify)
    }
}
