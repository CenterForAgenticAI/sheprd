package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneOffset

class UsageSummaryTest {
    private val wire = """
        {"range":"30d","since":1762560000000,"until":1765180800000,"bucket":"day",
         "totals":{"tokens":{"input":1630000,"cache_write_5m":0,"cache_write_1h":4520000,"cache_read":357000000,"output":1010000,"reasoning":118000},
           "processed":364000000,"cost":{"input":7.86,"cache_write":33.71,"cache_read":77.93,"output":22.70},
           "fast_cost":3.05,"fast_premium":1.52,"cache_savings":1569.15,"unpriced":4000000,"sessions":133,"active":28},
         "previous":{"tokens":{"input":1,"cache_write_5m":0,"cache_write_1h":0,"cache_read":0,"output":0,"reasoning":0},
           "processed":325000000,"cost":{"input":100.0,"cache_write":0,"cache_read":0,"output":0},
           "fast_cost":0,"fast_premium":0,"cache_savings":0,"unpriced":0,"sessions":120,"active":25},
         "series":[{"start":1762560000000,"agents":[{"agent":"claude","tokens":12000000,"cost":4.1},{"agent":"gemini","tokens":5,"cost":0.0}]},
                   {"start":1762646400000,"agents":[]}],
         "agents":[{"key":"claude","label":"claude","agent":null,"tokens":318000000,"cost":114.84,"priced":true}],
         "models":[{"key":"claude-opus-5-5","label":"claude-opus-5-5","agent":"claude","tokens":1,"cost":1.0,"priced":true}],
         "hosts":[{"key":"h1","label":"m4-pro-1","agent":null,"tokens":1,"cost":1.0,"priced":true}],
         "projects":[{"key":"herdr-gpui","label":"herdr-gpui","agent":null,"tokens":1,"cost":1.0,"priced":false}],
         "sessions":[{"id":"s1","title":"Fix login","agent":"claude","host":"m4-pro-1","project":"herdr-gpui","started_at":1,"updated_at":2,"tokens":1,"cost":1.0},
                     {"id":"s2","title":"  ","agent":null,"host":null,"project":null,"started_at":1,"updated_at":2,"tokens":1,"cost":1.0}],
         "machines":[{"id":"h1","label":"m4-pro-1"}],
         "future_field":true}
    """.trimIndent()

    @Test
    fun decodesWirePayload() {
        val summary = SheprdJson.decodeFromString<UsageSummary>(wire)
        assertEquals("30d", summary.range)
        assertFalse(summary.isHourly)
        assertEquals(364_000_000L, summary.totals.processed)
        assertEquals(4_520_000L, summary.totals.tokens.cacheWrite)
        assertEquals(142.20, summary.totals.cost.total, 0.001)
        assertEquals(2, summary.series.size)
        assertTrue(summary.series[1].agents.isEmpty())
        assertEquals(12_000_005.0, summary.series[0].total(UsageMetric.TOKENS), 0.0)
        assertEquals(listOf("claude", "gemini"), summary.agentOrder)
        assertNull(summary.agents.first().agent)
        assertEquals("claude", summary.models.first().agent)
        assertFalse(summary.projects.first().priced)
        assertEquals("m4-pro-1", summary.machines.first().label)
        assertEquals("Fix login", summary.sessions[0].displayTitle)
        assertEquals("herdr-gpui · Claude Code", summary.sessions[0].subtitle)
        assertEquals("Untitled", summary.sessions[1].displayTitle)
        assertEquals("", summary.sessions[1].subtitle)
    }

    @Test
    fun derivesTotalsLines() {
        val totals = SheprdJson.decodeFromString<UsageSummary>(wire).totals
        assertEquals(13_000_000L, totals.processedPerActive)
        assertEquals(11.03, totals.savingsMultiple!!, 0.01)
        assertEquals(98.31, totals.cachedInputPercent!!, 0.01)
        assertEquals(1.10, totals.unpricedPercent!!, 0.01)
        assertNull(UsageTotals().processedPerActive)
        assertNull(UsageTotals().savingsMultiple)
        assertNull(UsageTotals().cachedInputPercent)
    }

    @Test
    fun comparesAgainstPreviousPeriod() {
        val summary = SheprdJson.decodeFromString<UsageSummary>(wire)
        val tokens = summary.change(UsageMetric.TOKENS)!!
        assertEquals(12.0, tokens.percent, 0.01)
        assertEquals("▲ 12% vs previous 30d", tokens.describe(UsageRange.MONTH))
        assertEquals("▲ 42% vs previous 30d", summary.change(UsageMetric.COST)!!.describe(UsageRange.MONTH))
        assertEquals("▲ 4.5% vs previous 7d", UsageChange(4.5).describe(UsageRange.WEEK))
        assertEquals("No change vs previous 24h", UsageChange(0.01).describe(UsageRange.DAY))
        assertNull(summary.copy(previous = null).change(UsageMetric.COST))
        assertNull(summary.copy(previous = UsageTotals()).change(UsageMetric.TOKENS))
    }

    @Test
    fun formatsTokens() {
        assertEquals("364B", UsageFormat.tokens(364_000_000_000L))
        assertEquals("4.05B", UsageFormat.tokens(4_049_000_000L))
        assertEquals("118M", UsageFormat.tokens(118_000_000L))
        assertEquals("12K", UsageFormat.tokens(12_000L))
        assertEquals("1.63M", UsageFormat.tokens(1_630_000L))
        assertEquals("950", UsageFormat.tokens(950L))
        assertEquals("0", UsageFormat.tokens(0L))
        assertEquals("1M", UsageFormat.tokens(999_999L))
        assertEquals("1.2T", UsageFormat.tokens(1_200_000_000_000L))
    }

    @Test
    fun formatsCosts() {
        assertEquals("$114,841.73", UsageFormat.cost(114_841.73))
        assertEquals("$0.04", UsageFormat.cost(0.04))
        assertEquals("$0.00", UsageFormat.cost(Double.NaN))
        assertEquals("$114.8k", UsageFormat.costCompact(114_841.73))
        assertEquals("$22.70", UsageFormat.costCompact(22.7))
        assertEquals("$1k", UsageFormat.costCompact(1_000.0))
        assertEquals("$1M", UsageFormat.costCompact(999_990.0))
        assertEquals("$2.5M", UsageFormat.costCompact(2_500_000.0))
    }

    @Test
    fun formatsPercentsMultiplesAndDates() {
        assertEquals("0%", UsageFormat.percent(0.0))
        assertEquals("<0.1%", UsageFormat.percent(0.05))
        assertEquals("4.5%", UsageFormat.percent(4.5))
        assertEquals("87%", UsageFormat.percent(87.4))
        assertEquals("11×", UsageFormat.multiple(11.03))
        assertEquals("2.5×", UsageFormat.multiple(2.5))
        assertEquals("Nov 8", UsageFormat.bucketLabel(1_762_560_000_000L, hourly = false, zone = ZoneOffset.UTC))
        assertEquals("00:00", UsageFormat.bucketLabel(1_762_560_000_000L, hourly = true, zone = ZoneOffset.UTC))
        assertEquals("Sat, Nov 8", UsageFormat.bucketDetail(1_762_560_000_000L, hourly = false, zone = ZoneOffset.UTC))
    }

    @Test
    fun namesAndColorsAgents() {
        assertEquals("Claude Code", UsageAgents.displayName("claude"))
        assertEquals("Antigravity", UsageAgents.displayName("agy"))
        assertEquals("omp", UsageAgents.displayName("omp"))
        assertEquals("Gemini", UsageAgents.displayName("gemini"))
        assertEquals(0xFFD9825BL, UsageAgents.colorArgb("claude", dark = true))
        assertEquals(0xFFE4E2DCL, UsageAgents.colorArgb("codex", dark = true))
        assertNull(UsageAgents.colorArgb("gemini", dark = false))
        assertEquals(UsageRange.MONTH, UsageRange.DEFAULT)
        assertEquals(UsageRange.DAY, UsageRange.of("24h"))
        assertNull(UsageRange.of("1y"))
    }

    @Test
    fun demoDataIsDeterministicAndConsistent() {
        val nowMs = 1_765_180_800_000L
        val first = DemoUsageSummary.forDevice(DemoData.studio.device, UsageRange.MONTH, null, nowMs)!!
        val second = DemoUsageSummary.forDevice(DemoData.studio.device, UsageRange.MONTH, null, nowMs)!!
        assertEquals(first, second)
        assertEquals(30, first.series.size)
        assertFalse(first.isEmpty)
        assertEquals(first.series.sumOf { it.total(UsageMetric.TOKENS) }.toLong(), first.totals.processed)
        val tokens = first.totals.tokens
        assertEquals(first.totals.processed, tokens.input + tokens.cacheWrite + tokens.cacheRead + tokens.output)
        assertEquals(2, first.machines.size)
        assertNotNull(first.change(UsageMetric.COST))
        assertTrue(first.agents.zipWithNext().all { (a, b) -> a.cost >= b.cost })

        val hourly = DemoUsageSummary.forDevice(DemoData.studio.device, UsageRange.DAY, null, nowMs)!!
        assertTrue(hourly.isHourly)
        assertEquals(24, hourly.series.size)

        val oneHost = DemoUsageSummary.forDevice(DemoData.studio.device, UsageRange.MONTH, first.machines[1].id, nowMs)!!
        assertEquals(1, oneHost.hosts.size)
        assertTrue(oneHost.totals.processed < first.totals.processed)
        assertNull(DemoUsageSummary.forDevice("elsewhere", UsageRange.MONTH, null, nowMs))
    }
}
