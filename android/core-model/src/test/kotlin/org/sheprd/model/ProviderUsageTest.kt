package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProviderUsageTest {
    @Test
    fun decodesWirePayload() {
        val json = """
            {
              "enabled": true,
              "updated_ms": 1760000000000,
              "busy": false,
              "providers": [
                {
                  "id": "claude",
                  "name": "Claude",
                  "email": "dev@example.com",
                  "plan": "Max",
                  "windows": [
                    {
                      "kind": "weekly",
                      "label": "Weekly",
                      "used_percent": 84.25,
                      "resets_at_ms": 1760300000000,
                      "length_seconds": 604800
                    }
                  ],
                  "balances": [
                    {
                      "label": "Extra",
                      "text": "$12.50 of $50.00",
                      "remaining_percent": 75.0
                    }
                  ],
                  "dashboard_url": "https://claude.ai/settings/usage"
                }
              ]
            }
        """.trimIndent()
        val decoded = SheprdJson.decodeFromString<ProviderUsage>(json)
        assertTrue(decoded.enabled)
        assertEquals(1, decoded.providers.size)
        val claude = decoded.providers.first()
        assertEquals("claude", claude.id)
        assertEquals(84, claude.windows.first().percentUsed)
        assertEquals(16, claude.windows.first().percentLeft)
        assertEquals(75.0, claude.balances.first().remainingPercent!!, 0.01)
    }

    @Test
    fun paceDetectsDeficitAndReserve() {
        val nowMs = 1_760_000_000_000L
        val halfWeekMs = nowMs + (3.5 * 86_400_000.0).toLong()

        val overusing = UsageWindow("weekly", "Weekly", 75.0, halfWeekMs, 7 * 86_400L)
        val overPace = overusing.pace(nowMs)
        assertNotNull(overPace)
        assertTrue(overPace!!.isOverusing)
        assertTrue(overusing.isOverusing(nowMs))
        assertNotNull(overPace.runsOutInSeconds)
        assertTrue(overPace.describe(75.0).contains("25% in deficit"))
        assertTrue(overPace.describe(75.0).contains("Runs out in"))

        val healthy = UsageWindow("weekly", "Weekly", 30.0, halfWeekMs, 7 * 86_400L)
        val okPace = healthy.pace(nowMs)
        assertNotNull(okPace)
        assertFalse(okPace!!.isOverusing)
        assertFalse(healthy.isOverusing(nowMs))
        assertNull(okPace.runsOutInSeconds)
        assertEquals("20% in reserve · Lasts until reset", okPace.describe(30.0))
    }

    @Test
    fun countdownAndDemoSummary() {
        assertEquals("47m", UsageWindow.countdown(47 * 60.0))
        assertEquals("2h 53m", UsageWindow.countdown(2 * 3600.0 + 53 * 60.0))
        assertEquals("4d 11h", UsageWindow.countdown(4 * 86_400.0 + 11 * 3600.0))

        val nowMs = 1_760_000_000_000L
        val studio = DemoProviderUsage.forDevice(DemoData.studio.device, nowMs)!!
        val laptop = DemoProviderUsage.forDevice(DemoData.laptop.device, nowMs)!!
        assertNull(DemoProviderUsage.forDevice("elsewhere", nowMs))

        val summary = ProviderUsageSummary.of(listOf(studio, laptop), nowMs)
        assertEquals(4, summary.connected)
        assertEquals(1, summary.overusing)
        assertEquals(84, summary.highestUsedPercent)
        assertEquals("1 overusing", summary.settingsValue)
        assertEquals("claude", studio.sortedProviders(nowMs).first().id)
    }
}
