package com.suryaprofiler.protocol

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DaemonEventTest {
    @Test fun parsesState() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"state","state":{"screen_on":true,"locked":false,
                   "active":"balance","reason":"base"}}""",
            ),
        ) as DaemonEvent.State
        assertTrue(ev.state.screenOn)
        assertEquals("balance", ev.state.active)
        assertEquals("base", ev.state.reason)
        assertNull(ev.state.srcPkg)
    }

    @Test fun parsesApplied() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"applied","profile":"game","reason":"app",
                   "src_pkg":"com.stove.epic7.google","ok":true,"applied":true,
                   "wrote":4,"verified":4,"failed":0,"ms":120,"settle_ms":400}""",
            ),
        ) as DaemonEvent.Applied
        assertEquals("game", ev.profile)
        assertEquals(4, ev.wrote)
        assertTrue(ev.ok)
    }

    @Test fun parsesAppliedFailureReason() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"applied","profile":"game","reason":"app","ok":false,
                   "applied":false,"wrote":0,"verified":0,"failed":1,
                   "error":"policy0.scaling_max_freq: write rejected",
                   "ms":12,"settle_ms":400}""",
            ),
        ) as DaemonEvent.Applied
        assertEquals(false, ev.ok)
        assertEquals("policy0.scaling_max_freq: write rejected", ev.error)
    }

    @Test fun parsesRestoredHoldFailure() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"restored","ok":false,"wrote":0,"verified":0,"failed":0,
                   "saver_ok":false,"input_suspend_ok":true,"thermal_ok":true}""",
            ),
        ) as DaemonEvent.Restored
        assertEquals(false, ev.ok)
        assertEquals(false, ev.saverOk)
    }

    @Test fun parsesEnvAndDiag() {
        val env = DaemonEvent.parse(
            JSONObject("""{"event":"env","env":{"battery_pct":80,"charging":true}}"""),
        ) as DaemonEvent.Env
        assertEquals(80, env.env.batteryPct)
        assertEquals(true, env.env.charging)

        val diag = DaemonEvent.parse(
            JSONObject(
                """{"event":"diag","diag":{"pid":7,"holds":{"saver_held":true},
                   "config":{"enabled":true,"dynamic":true,"base_profile":"balance"},
                   "env":{"battery_pct":79}}}""",
            ),
        ) as DaemonEvent.Diag
        assertEquals(7, diag.diag?.pid)
        assertEquals(true, diag.diag?.saverHeld)
        assertEquals(79, diag.env?.batteryPct)
    }

    @Test fun parsesCpufreqInsight() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"cpufreq","snapshot":{
                   "little":{"policy":"policy0","lowest_khz":300000,
                     "live_min_khz":576000,"current_khz":576000,
                     "at_floor_pct":90.0,"total_ticks":1000,
                     "states":[{"khz":576000,"ticks":900,"pct":90.0}]},
                   "big":{"policy":"policy6","lowest_khz":300000,
                     "live_min_khz":652800,"current_khz":652800,
                     "at_floor_pct":80.0,"total_ticks":1000,
                     "states":[{"khz":652800,"ticks":800,"pct":80.0}]}}}""",
            ),
        ) as DaemonEvent.Cpufreq
        assertEquals("policy0", ev.snapshot.little?.policy)
        assertEquals(576000, ev.snapshot.little?.liveMinKhz)
        assertEquals(90.0, ev.snapshot.little?.atFloorPct)
        assertEquals(652800, ev.snapshot.big?.states?.first()?.khz)
    }

    @Test fun parsesDiagFloorFields() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"diag","diag":{
                   "pid":7,"config":{"enabled":true,"dynamic":true,"base_profile":"balance"},
                   "profile_floor_little_mhz":576,"profile_floor_big_mhz":652,
                   "msm_floor_little_mhz":1612,"msm_floor_big_mhz":1843,
                   "lowest_opp_little_mhz":300,"lowest_opp_big_mhz":300}}""",
            ),
        ) as DaemonEvent.Diag
        assertEquals(576, ev.diag?.profileFloorLittleMhz)
        assertEquals(1612, ev.diag?.msmFloorLittleMhz)
        assertEquals(300, ev.diag?.lowestOppBigMhz)
    }

    @Test fun parsesUnknownWithoutCrashing() {
        val ev = DaemonEvent.parse(JSONObject("""{"event":"future_thing","x":1}"""))
        assertTrue(ev is DaemonEvent.Unknown)
    }

    @Test fun parsesStatsWithHeals() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"stats","entries":[{"t":1,"to":"game","reason":"app"}],
                   "heals_total":2,"heals_last_t":3,"heals_last_keys":4}""",
            ),
        ) as DaemonEvent.Stats
        assertEquals(1, ev.entries.size)
        assertEquals(2L, ev.heals.total)
        assertEquals(4, ev.heals.lastKeys)
    }

    @Test fun parsesInsightPayloads() {
        val wake = DaemonEvent.parse(
            JSONObject(
                """{"event":"wakeups","snapshot":{"source":"wakeup","base":"mark",
                   "age_s":120,"awake_ms":5000,"rows":[
                   {"name":"wlan_wake","awake_ms":1200,"active":3,"wakeups":2,"prevent_ms":0}]}}""",
            ),
        ) as DaemonEvent.Wakeups
        assertEquals("mark", wake.snapshot.base)
        assertEquals(1, wake.snapshot.rows.size)
        assertEquals(1200L, wake.snapshot.rows[0].awakeMs)

        val drain = DaemonEvent.parse(
            JSONObject(
                """{"event":"top_drain","snapshot":{"source":"power","unit":"mAh",
                   "total":100,"since":"1h","rows":[
                   {"value":30,"share_pct":30,"kind":"hw","label":"Screen"}]}}""",
            ),
        ) as DaemonEvent.TopDrain
        assertEquals(100.0, drain.snapshot.total, 0.01)
        assertEquals("Screen", drain.snapshot.rows[0].label)

        val cpu = DaemonEvent.parse(
            JSONObject(
                """{"event":"cpu_now","snapshot":{"elapsed_ms":2000,"rows":[
                   {"pid":7,"uid":10123,"name":"com.foo","pkg":"com.foo","cpu_pct":12.5}]}}""",
            ),
        ) as DaemonEvent.CpuNow
        assertEquals(12.5, cpu.snapshot.rows[0].cpuPct, 0.01)

        val battery = DaemonEvent.parse(
            JSONObject(
                """{"event":"battery","snapshot":{"health_code":2,"health":"Good",
                   "level":85,"temp_c":32.0,"voltage_v":4.4}}""",
            ),
        ) as DaemonEvent.Battery
        assertEquals("Good", battery.snapshot.health)
        assertEquals(85, battery.snapshot.level)
    }

    @Test fun parsesAlert() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"alert","kind":"temp","title":"Battery at 45.0 °C",
                   "body":"cool down","notify":true}""",
            ),
        ) as DaemonEvent.Alert
        assertEquals("temp", ev.kind)
        assertTrue(ev.notify)
        assertEquals("cool down", ev.body)
    }

    @Test fun restoredCarriesHoldSurfaces() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"restored","ok":false,"wrote":1,"verified":1,"failed":0,
                   "saver_ok":true,"input_suspend_ok":false,"thermal_ok":true}""",
            ),
        ) as DaemonEvent.Restored
        assertEquals(false, ev.ok)
        assertEquals(false, ev.inputSuspendOk)
    }

    @Test fun reportCarriesEnergyDigest() {
        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"report","snapshot":{"window_s":86400,
                   "on_mwh":120.5,"off_mwh":30.25,"charge_mwh":900.0,
                   "on_min":180,"off_min":720,"avg_w_on":2.4,
                   "avg_w_off":0.04,"peak_w":6.1,"peak_temp_c":49.5,
                   "days":[{"day":"2026-12-10","on_mwh":120.5,"off_mwh":30.25,
                            "charge_mwh":900.0,"on_min":180,"off_min":720,
                            "avg_temp_c":38.0,"max_temp_c":49.5}],
                   "by_profile":[{"key":"game","mwh":80.0,"min":60}],
                   "by_package":[{"key":"com.example.game","mwh":80.0,"min":60}]}}""",
            ),
        ) as DaemonEvent.Report
        assertEquals(86400, ev.snapshot.windowS)
        assertEquals(2.4, ev.snapshot.avgWOn!!, 1e-9)
        assertEquals(49.5f, ev.snapshot.peakTempC!!, 1e-3f)
        val day = ev.snapshot.days.single()
        assertEquals("2026-12-10", day.day)
        assertEquals(120.5, day.onMwh, 1e-9)
        assertEquals(180, day.onMin)
        assertEquals("game", ev.snapshot.byProfile.single().key)
        assertEquals("com.example.game", ev.snapshot.byPackage.single().key)
    }

    @Test fun uidCarriesResidencyRows() {        val ev = DaemonEvent.parse(
            JSONObject(
                """{"event":"uid","snapshot":{"source":"/proc/uid_time_in_state",
                   "little_freqs":[576000,1248000],"big_freqs":[652800,979200],
                   "rows":[{"uid":10123,"package":"com.example.game",
                            "total_ticks":1000,"little_ticks":400,"big_ticks":600,
                            "top_khz":979200,"top_pct":60.0}]}}""",
            ),
        ) as DaemonEvent.Uid
        assertEquals("/proc/uid_time_in_state", ev.snapshot.source)
        val row = ev.snapshot.rows.single()
        assertEquals(10123, row.uid)
        assertEquals("com.example.game", row.pkg)
        assertEquals(600, row.bigTicks)
        assertEquals(979200, row.topKhz)
    }
}
