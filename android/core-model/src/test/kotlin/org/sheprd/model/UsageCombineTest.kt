package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class UsageCombineTest {
    private fun summary(
        hosts: List<Pair<String, Long>>,
        series: List<Pair<Long, Long>> = emptyList(),
        sessions: List<Pair<String, Long>> = emptyList(),
        until: Long = 1000L,
    ): UsageSummary {
        val processed = hosts.sumOf { it.second }
        return UsageSummary(
            range = "7d",
            since = series.firstOrNull()?.first ?: 0L,
            until = until,
            totals = UsageTotals(processed = processed, cost = UsageCostBreakdown(output = processed.toDouble()), sessions = sessions.size.toLong(), active = 1L),
            previous = UsageTotals(processed = 1L, active = 2L),
            series = series.map { (start, tokens) ->
                UsageSeriesPoint(start, if (tokens > 0L) listOf(UsageAgentAmount("claude", tokens, 1.0)) else emptyList())
            },
            agents = listOf(UsageShare("claude", tokens = processed, cost = processed.toDouble())),
            hosts = hosts.map { UsageShare(it.first, tokens = it.second, cost = it.second.toDouble()) },
            sessions = sessions.map { UsageSessionRow(it.first, tokens = it.second, cost = it.second.toDouble()) },
            machines = hosts.map { UsageMachine(it.first) },
        )
    }

    @Test
    fun eachMachineIsOwnedByTheComputerWithTheMostOfIt() {
        val a = summary(listOf("a" to 100L, "b" to 10L))
        val b = summary(listOf("b" to 50L))
        val owners = UsageCombine.owners(listOf("A" to a, "B" to b))
        assertEquals(mapOf("a" to "A", "b" to "B"), owners)
        assertEquals(UsageCombine.Part.Hosts(listOf("a")), UsageCombine.part("A", a, owners))
        assertEquals(UsageCombine.Part.Whole, UsageCombine.part("B", b, owners))
    }

    @Test
    fun aComputerWithOnlySyncedMachinesAddsNothing() {
        val a = summary(listOf("a" to 100L))
        val b = summary(listOf("a" to 100L))
        val owners = UsageCombine.owners(listOf("A" to a, "B" to b))
        assertEquals(mapOf("a" to "A"), owners)
        assertEquals(UsageCombine.Part.Nothing, UsageCombine.part("B", b, owners))
    }

    @Test
    fun mergeSumsTotalsSeriesAndShares() {
        val a = summary(listOf("a" to 30L), listOf(1L to 10L, 2L to 20L), listOf("s1" to 30L))
        val b = summary(listOf("b" to 5L), listOf(2L to 5L, 3L to 0L), listOf("s2" to 5L, "s1" to 30L), until = 2000L)
        val merged = UsageCombine.merge(listOf(a, b))
        assertNotNull(merged)
        merged!!
        assertEquals(35L, merged.totals.processed)
        assertEquals(35.0, merged.totals.cost.total, 0.0)
        assertEquals(3L, merged.totals.sessions)
        assertEquals(2000L, merged.until)
        // Both series are two buckets long, so the merge keeps the latest two.
        assertEquals(listOf(2L, 3L), merged.series.map { it.start })
        assertEquals(25.0, merged.series[0].total(UsageMetric.TOKENS), 0.0)
        assertEquals(1L, merged.totals.active)
        assertEquals(2L, merged.previous?.processed)
        assertEquals(2L, merged.previous?.active)
        assertEquals(listOf(35L), merged.agents.map { it.tokens })
        assertEquals(listOf("a", "b"), merged.hosts.map { it.key })
        assertEquals(listOf("s1", "s2"), merged.sessions.map { it.id })
        assertEquals(listOf("a", "b"), merged.machines.map { it.id })
    }

    @Test
    fun mergeOfOneIsItself() {
        val a = summary(listOf("a" to 30L), listOf(1L to 10L))
        assertSame(a, UsageCombine.merge(listOf(a)))
        assertNull(UsageCombine.merge(emptyList()))
    }
}
