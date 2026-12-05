package com.suryaprofiler.ui

import com.suryaprofiler.protocol.PowerBucket
import com.suryaprofiler.protocol.PowerSample
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PowerModelTest {
    private fun bucket(
        t: Long,
        avgUa: Long,
        avgUv: Long = 4_000_000,
        dur: Long = 60_000,
        pct: Int? = null,
        screenOn: Boolean = true,
        pkg: String? = null,
        profile: String? = null,
        scenario: String? = null,
        minUa: Long = avgUa,
        maxUa: Long = avgUa,
        avgTemp: Float? = null,
        maxTemp: Float? = null,
        samples: Int = 1,
        startMs: Long? = null,
        endMs: Long? = null,
        energyMwh: Double? = null,
        segmentId: String? = null,
    ) = PowerBucket(
        tMs = t,
        pct = pct,
        avgUa = avgUa,
        minUa = minUa,
        maxUa = maxUa,
        avgUv = avgUv,
        avgTempC = avgTemp,
        maxTempC = maxTemp,
        screenOn = screenOn,
        durMs = dur,
        samples = samples,
        pkg = pkg,
        profile = profile,
        scenario = scenario,
        startMs = startMs,
        endMs = endMs,
        energyMwh = energyMwh,
        segmentId = segmentId,
    )

    @Test
    fun screenOffDrainGroupsContiguousBucketsAndSkipsShortPeriods() {
        val long = (0 until 31).map { i ->
            bucket(
                t = i * 60_000L,
                avgUa = 1_000,
                pct = 80 - i / 10,
                screenOn = false,
                startMs = i * 60_000L,
                endMs = (i + 1) * 60_000L,
            )
        }
        val drains = screenOffDrains(long)
        assertEquals(1, drains.size)
        assertEquals(31, drains[0].minutes)
        assertEquals(80, drains[0].pctStart)
        assertEquals(77, drains[0].pctEnd)
        assertEquals(3, drains[0].pctLost)
        assertTrue(drains[0].ratePerHour > 5.0)
        assertTrue("last period has no screen-on bucket", drains[0].ongoing)

        val short = (0 until 10).map { i ->
            bucket(
                t = i * 60_000L,
                avgUa = 1_000,
                pct = 80,
                screenOn = false,
                startMs = i * 60_000L,
                endMs = (i + 1) * 60_000L,
            )
        }
        assertTrue(screenOffDrains(short).isEmpty())
    }

    @Test
    fun screenOffDrainSplitsGapsAndCharging() {
        fun offbase(startMin: Int) = (0 until 35).map { i ->
            bucket(
                t = (startMin + i) * 60_000L,
                avgUa = 1_000,
                pct = 80 - i / 10,
                screenOn = false,
                startMs = (startMin + i) * 60_000L,
                endMs = (startMin + i + 1) * 60_000L,
            )
        }
        val gap = offbase(0) + offbase(300)
        assertEquals(2, screenOffDrains(gap).size)

        val charging = offbase(0) + listOf(
            bucket(
                t = 35 * 60_000L,
                avgUa = -500_000,
                pct = 80,
                screenOn = false,
                startMs = 35 * 60_000L,
                endMs = 36 * 60_000L,
            ),
        ) + offbase(36)
        val split = screenOffDrains(charging)
        assertEquals(2, split.size)
        assertTrue(split.all { it.pctLost >= 0 })
    }

    private fun sample(
        currentUa: Long? = null,
        voltageUv: Long? = 4_000_000,
        pct: Int? = 80,
        status: String? = "discharging",
        counter: Long? = null,
        fullMah: Int? = null,
        inputSuspend: Boolean? = false,
        chargeEnabled: Boolean? = true,
    ) = PowerSample(
        tMs = 1,
        pct = pct,
        status = status,
        currentUa = currentUa,
        voltageUv = voltageUv,
        tempC = 32.0f,
        chargeCounterUah = counter,
        chargeFullMah = fullMah,
        cycleCount = 34,
        inputSuspend = inputSuspend,
        chargeEnabled = chargeEnabled,
        input = null,
        screenOn = true,
        pkg = null,
        profile = null,
    )

    @Test fun powerIsSignedBatterySide() {
        assertEquals(-4_000.0, powerMw(-1_000_000, 4_000_000)!!, 0.01)
        assertEquals(4_000.0, powerMw(1_000_000, 4_000_000)!!, 0.01)
        assertNull(powerMw(null, 4_000_000))
        assertNull(powerMw(1_000_000, 0))
    }

    @Test fun formatsCurrentAndPower() {
        assertEquals("1.24 A", formatCurrent(-1_240_000))
        assertEquals("842 mA", formatCurrent(842_000))
        assertEquals("5.12 W", formatPower(-5_120.0))
        assertEquals("412 mW", formatPower(412.0))
        assertEquals("4.12 V", formatVoltage(4_120_000))
        assertEquals("32.4 °C", formatPowerTemp(32.4f))
    }

    @Test fun directionAndLabelsFollowTheSign() {
        assertEquals("charging", powerDirection(sample(-1_000_000, status = "discharging")))
        assertEquals("usage", powerDirection(sample(800_000)))
        assertEquals("idle", powerDirection(sample(5_000)))
        assertEquals("Not charging", statusLabel("not_charging"))
        assertEquals("—", statusLabel(null))
    }

    @Test fun warningsExplainBypassGuardAndMismatch() {
        assertTrue(powerWarnings(sample(800_000, status = "charging")).isNotEmpty())
        assertTrue(powerWarnings(sample(-500_000, inputSuspend = true)).any { it.contains("bypass") })
        assertTrue(
            powerWarnings(sample(-500_000, chargeEnabled = false)).any { it.contains("guard") },
        )
        assertTrue(
            powerWarnings(sample(null, voltageUv = null)).any { it.contains("unavailable") },
        )
    }

    @Test fun estimatesChargeAndDischargeTime() {
        val charging = sample(
            currentUa = -2_000_000,
            status = "charging",
            pct = 80,
            counter = 4_000_000,
            fullMah = 5_000,
        )
        assertEquals("30m", estimateToFull(charging))
        val empty = sample(currentUa = 1_000_000, pct = 50, counter = null)
        assertEquals("2h 34m", estimateToEmpty(empty))
        assertNull(estimateToFull(sample(1_000_000)))
    }

    @Test fun mergesLegacySameMinuteByDurationAndClipsWindow() {
        val t0 = 1_700_000_000_000
        val hist = bucket(t0, 100_000)
        val live = bucket(t0, -100_000).copy(tMs = t0)
        val merged = mergeBuckets(listOf(hist), listOf(live, bucket(t0 + 60_000, 200_000)))
        assertEquals(2, merged.size)
        assertEquals(0L, merged[0].avgUa)
        val points = powerPoints(merged, emptyList(), 3600, t0 + 120_000)
        assertEquals(2, points.size)
        assertEquals(0.0, points[0].mw, 0.01)
        val clipped = powerPoints(merged, emptyList(), 1, t0 + 120_000)
        assertTrue(clipped.isEmpty())
    }

    @Test fun mergeKeepsFiftyFourSecondAttributionAndThreeUnknownSeconds() {
        val t0 = 1_700_000_000_000
        val attributed = bucket(
            t0, -1_000_000, dur = 54_000, screenOn = true, pkg = "app", profile = "game",
            minUa = -2_000_000, maxUa = -500_000, avgTemp = 30f, maxTemp = 31f, samples = 18,
        )
        val unknown = bucket(
            t0, 3_000_000, avgUv = 4_200_000, dur = 3_000, screenOn = false,
            minUa = 2_900_000, maxUa = 3_100_000, avgTemp = 40f, maxTemp = 40f,
        )
        val merged = mergeBuckets(listOf(attributed, unknown), emptyList()).single()
        assertEquals(57_000L, merged.durMs)
        assertEquals(19, merged.samples)
        assertEquals(-789_474L, merged.avgUa)
        assertEquals(4_010_526L, merged.avgUv)
        assertEquals(30.526316f, merged.avgTempC!!, 0.000_01f)
        assertEquals(-2_000_000L, merged.minUa)
        assertEquals(3_100_000L, merged.maxUa)
        assertTrue(merged.screenOn)
        assertEquals("app", merged.pkg)
        assertEquals("game", merged.profile)
    }

    @Test fun mergeWeightsTwelveAndFortyEightSecondPowerSegments() {
        val t0 = 1_700_000_000_000
        val charging = bucket(t0, -1_000_000, dur = 12_000, pkg = "a", profile = "game", avgTemp = 20f)
        val usage = bucket(
            t0, 3_000_000, avgUv = 4_200_000, dur = 48_000, screenOn = false,
            pkg = "b", profile = "sleep", avgTemp = 40f,
        )
        val merged = mergeBuckets(listOf(charging, usage), emptyList()).single()
        assertEquals(60_000L, merged.durMs)
        assertEquals(2_200_000L, merged.avgUa)
        assertEquals(4_160_000L, merged.avgUv)
        assertEquals(36f, merged.avgTempC!!, 0.000_01f)
        assertFalse(merged.screenOn)
        assertNull(merged.pkg)
        assertEquals("sleep", merged.profile)
    }

    @Test fun unknownAttributionWinsWhenItHasMoreDuration() {
        val t0 = 1_700_000_000_000
        val attributed = bucket(t0, 100_000, dur = 3_000, pkg = "app", profile = "game")
        val unknown = bucket(t0, 300_000, dur = 54_000)
        val merged = mergeBuckets(listOf(attributed, unknown), emptyList()).single()
        assertEquals(57_000L, merged.durMs)
        assertTrue(merged.screenOn)
        assertNull(merged.pkg)
        assertNull(merged.profile)
    }

    @Test fun distinctSameMinuteSegmentsStaySeparateButCumulativeUpdatesReplace() {
        val t0 = 1_700_000_000_000
        val first = bucket(t0, 100_000, dur = 12_000, segmentId = "segment-1")
        val second = bucket(t0, 300_000, dur = 48_000, segmentId = "segment-2")
        assertEquals(2, mergeBuckets(listOf(first), listOf(second)).size)
        val cumulative = second.copy(durMs = 60_000)
        val merged = mergeBuckets(listOf(first.copy(segmentId = "segment-2")), listOf(cumulative)).single()
        assertEquals(60_000L, merged.durMs)
        assertEquals(300_000L, merged.avgUa)
    }

    @Test fun aggregatePowerLabelsExposeChargeAndUsageSign() {
        assertEquals("Charge 5.12 W", formatPowerWithDirection(-5_120.0))
        assertEquals("Usage 412 mW", formatPowerWithDirection(412.0))
        assertEquals("Idle 0 mW", formatPowerWithDirection(0.0))
        assertEquals("—", formatPowerWithDirection(null))
    }

    @Test fun chartRangeIncludesZero() {
        val usage = listOf(PowerPoint(0, 500.0, true), PowerPoint(1, 1500.0, true))
        val r = chartRange(usage)
        assertTrue(r.minMw < 0)
        assertTrue(r.maxMw > 1500.0)
        val charging = listOf(PowerPoint(0, -2000.0, true))
        assertTrue(chartRange(charging).maxMw > 0)
    }

    @Test fun appStatsWeightByDurationAndSkipScreenOff() {
        val t0 = 1_700_000_000_000
        val rows = listOf(
            bucket(t0, -1_000_000, pct = 80, pkg = "a", avgTemp = 30f, maxTemp = 31f),
            bucket(t0 + 60_000, -2_000_000, pct = 79, pkg = "a", avgTemp = 34f, maxTemp = 35f),
            bucket(t0 + 120_000, 500_000, pct = 78, screenOn = false, pkg = "a"),
            bucket(t0 + 180_000, 700_000, pct = 77, screenOn = true, pkg = null),
        )
        val stats = appStats(rows)
        assertEquals(1, stats.size)
        assertEquals("a", stats[0].pkg)
        assertEquals(120_000L, stats[0].durMs)
        assertEquals(-1_500_000.0, stats[0].avgUa, 0.01)
        assertEquals(32.0, stats[0].avgTempC ?: 0.0, 0.01)
        assertEquals(35.0f, stats[0].maxTempC)
    }

    @Test fun profileStatsIncludeSleep() {
        val rows = listOf(
            bucket(1, 200_000, profile = "balance"),
            bucket(2, 50_000, screenOn = false, profile = "sleep"),
        )
        val stats = profileStats(rows)
        assertEquals(2, stats.size)
        assertEquals("balance", stats[0].profile)
        assertTrue(stats.any { it.profile == "sleep" })
    }

    @Test fun scenarioStatsWeightByDurationAndIncludeSleep() {
        val rows = listOf(
            bucket(1, -300_000, scenario = "video", dur = 40_000),
            bucket(2, 300_000, scenario = "sleep", screenOn = false, dur = 20_000),
            bucket(3, -100_000, scenario = null, dur = 5_000),
        )
        val stats = scenarioStats(rows)
        assertEquals("unlabeled buckets are never invented", 2, stats.size)
        val video = stats.first { it.scenario == "video" }
        assertEquals(40_000L, video.durMs)
        assertEquals(-1200.0, video.avgMw, 0.01)
        val sleep = stats.first { it.scenario == "sleep" }
        assertEquals(1200.0, sleep.avgMw, 0.01)
    }

    @Test fun mergeDominatesScenarioByDurationAndScenarioLabelsAreStable() {
        val merged = mergePowerBuckets(
            bucket(1, 100, scenario = "video", dur = 20_000),
            bucket(1, 100, scenario = "sleep", screenOn = false, dur = 40_000),
        )
        assertEquals("sleep", merged.scenario)
        // Stable label mapping (daemon ids never change).
        assertEquals("Sleep", ScenarioLabels.of("sleep"))
        assertEquals("Short-form video", ScenarioLabels.of("short"))
        assertEquals("Screen on", ScenarioLabels.of("idle"))
        assertEquals("Screen on", ScenarioLabels.of("unknown"))
    }

    @Test fun chargeSessionIntegratesNegativeCurrent() {
        val t0 = 1_700_000_000_000
        val rows = listOf(
            bucket(t0, -1_000_000, pct = 80, profile = "game", minUa = -1_000_000),
            bucket(t0 + 60_000, -2_000_000, pct = 78, profile = "game", minUa = -2_000_000),
        )
        val s = latestChargeSession(rows)!!
        assertTrue(s.ongoing)
        assertEquals(80, s.startPct)
        assertEquals(78, s.endPct)
        assertEquals(50.0, s.addedMah, 0.01)
        assertEquals(8_000.0, s.peakMw, 0.01)
        assertEquals(120_000L, s.durMs)

        val after = rows + bucket(t0 + 120_000, 800_000, pct = 77)
        val done = latestChargeSession(after)!!
        assertEquals(false, done.ongoing)
        assertNotNull(done.endMs)
    }

    @Test fun chargeSessionUsesExplicitEndTimeWhenPresent() {
        val t0 = 1_700_000_000_000
        val rows = listOf(
            bucket(t0, -1_000_000, dur = 12_000, startMs = t0 - 5_000, endMs = t0 + 7_000),
            bucket(t0 + 60_000, -2_000_000, dur = 48_000, startMs = t0 + 55_000, endMs = t0 + 103_000),
        )
        val session = latestChargeSession(rows)!!
        assertEquals(t0, session.startMs)
        assertEquals(t0 + 103_000, session.endMs)
        assertEquals(60_000L, session.durMs)
    }

    @Test fun batteryHealthUsesDeviceDesignCapacity() {
        val s = sample(chargeEnabled = true, fullMah = 5_008)
        assertEquals("5008 mAh · 97% of 5160 · 34 cycles", batteryHealthLabel(s))
    }
}
