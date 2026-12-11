package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MachineFrameTests {
    @Test
    fun pacerBacksOffWhenIdleAndResetsOnChange() {
        val pacer = MachineFramePacer()
        assertEquals(MachineFramePacer.LIVE_FAST_MS, pacer.nextDelayMs())
        assertEquals(MachineFramePacer.LIVE_FAST_MS * 2, pacer.record(changed = false, rttMs = 80, expanded = false))
        assertEquals(MachineFramePacer.LIVE_FAST_MS * 4, pacer.record(changed = false, rttMs = 80, expanded = false))
        assertEquals(MachineFramePacer.LIVE_MAX_IDLE_MS, pacer.record(changed = false, rttMs = 80, expanded = false))
        assertEquals(MachineFramePacer.LIVE_FAST_MS, pacer.record(changed = true, rttMs = 80, expanded = false))
    }

    @Test
    fun pacerAdaptsWidthAndSlowMode() {
        val pacer = MachineFramePacer(width = 640)
        pacer.record(changed = true, rttMs = 900, expanded = false)
        assertTrue(pacer.requestParams(expanded = false).first < 640)

        pacer.setMode(MachineStreamMode.SLOW)
        val (w, q) = pacer.requestParams(expanded = true)
        assertTrue(w <= 480)
        assertEquals(45, q)
        assertEquals(MachineFramePacer.SLOW_FAST_MS, pacer.nextDelayMs())

        pacer.toggleSpeed()
        assertEquals(MachineStreamMode.ON_ACTION, pacer.mode)
        assertEquals(false, pacer.mode.pollsPeriodically)
        assertEquals(65, pacer.requestParams(expanded = false).second)
        pacer.toggleSpeed()
        assertEquals(MachineStreamMode.LIVE, pacer.mode)
    }

    @Test
    fun homeDecodesMachinesAndResolvesPaneBinding() {
        val json = """
            {
              "api": 1,
              "computer": "Studio",
              "fingerprint": "AA:BB",
              "connected": true,
              "waiting": 0,
              "workspaces": [],
              "machines": [
                {
                  "name": "linux-dev",
                  "os": "linux",
                  "state": "running",
                  "panes": ["w1:p2"],
                  "workspaces": ["w1"],
                  "action_seq": 5,
                  "last_action": "Clicking (640, 400)"
                }
              ]
            }
        """.trimIndent()
        val home = SheprdJson.decodeFromString(Home.serializer(), json)
        assertEquals(1, home.machines.size)
        val vm = home.machineFor("w1:p2", null)
        assertEquals("linux-dev", vm?.name)
        assertEquals(5L, vm?.actionSeq)
        assertEquals("Clicking (640, 400)", vm?.lastAction)
        assertEquals("linux-dev", home.machineFor("other", "w1")?.name)
        assertNull(home.machineFor("other", "w2"))
    }
}
