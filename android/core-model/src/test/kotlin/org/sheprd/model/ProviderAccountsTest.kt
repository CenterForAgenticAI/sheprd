package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class ProviderAccountsTest {
    private val nowMs = 1_760_000_000_000L
    private val resetMs = nowMs + 3 * 86_400_000L

    private fun claude(email: String?, used: Double = 15.0) = ProviderReading(
        id = "claude",
        name = "Claude",
        email = email,
        windows = listOf(UsageWindow("weekly", "Weekly", used, resetMs, 7 * 86_400L)),
    )

    private fun antigravity(resetAtMs: Long, used: Double = 92.0) = ProviderReading(
        id = "antigravity",
        name = "Antigravity",
        windows = listOf(
            UsageWindow("named", "Claude/GPT weekly", 0.0, null, null),
            UsageWindow("weekly", "Gemini weekly", used, resetAtMs, 7 * 86_400L),
        ),
    )

    private fun usage(updatedMs: Long, vararg readings: ProviderReading) =
        ProviderUsage(updatedMs = updatedMs, providers = readings.toList())

    @Test
    fun sameEmailListsOnceAcrossComputers() {
        val mac = usage(nowMs - 60_000L, claude("Me@Example.com"))
        val mini = usage(nowMs, claude("me@example.com"), claude("work@example.com"))

        val accounts = ProviderAccounts.merge(listOf(mac, mini))

        assertEquals(listOf("Me@Example.com", "work@example.com"), accounts.map { it.reading.email })
        assertEquals(listOf(0, 1), accounts[0].computers)
        assertEquals(listOf(1), accounts[1].computers)
    }

    @Test
    fun freshestReadingIsShown() {
        val stale = usage(nowMs - 3_600_000L, claude("me@example.com", used = 5.0))
        val fresh = usage(nowMs, claude("me@example.com", used = 15.0))

        val account = ProviderAccounts.merge(listOf(stale, fresh)).single()

        assertEquals(15.0, account.reading.windows.single().usedPercent, 0.0)
        assertEquals(listOf(1, 0), account.computers)
    }

    @Test
    fun accountsWithoutEmailMatchByResetTimes() {
        val mac = usage(nowMs, antigravity(resetMs))
        val mini = usage(nowMs, antigravity(resetMs + 50_000L, used = 91.0))
        val other = usage(nowMs, antigravity(resetMs + 86_400_000L))

        val accounts = ProviderAccounts.merge(listOf(mac, mini, other))

        assertEquals(listOf(listOf(0, 1), listOf(2)), accounts.map { it.computers })
        val unstarted = antigravity(resetMs, used = 0.0)
        assertFalse(ProviderAccounts.sameAccount(unstarted, unstarted))
    }

    @Test
    fun disabledOrMissingSnapshotsTakeNoPart() {
        val off = ProviderUsage(enabled = false, updatedMs = nowMs, providers = listOf(claude("me@example.com")))
        val on = usage(nowMs - 60_000L, claude("me@example.com"))

        val accounts = ProviderAccounts.merge(listOf(null, off, on))

        assertEquals(listOf(listOf(2)), accounts.map { it.computers })
    }

    @Test
    fun sortedPutsOverusingFirst() {
        val mac = usage(nowMs, claude("calm@example.com", used = 1.0), claude("busy@example.com", used = 95.0))

        val sorted = ProviderAccounts.sorted(ProviderAccounts.merge(listOf(mac)), nowMs)

        assertEquals("busy@example.com", sorted.first().reading.email)
    }

    @Test
    fun summaryCountsSharedAccountOnce() {
        val mac = usage(nowMs, claude("me@example.com", used = 92.0), antigravity(resetMs))
        val mini = usage(nowMs, claude("me@example.com", used = 92.0), antigravity(resetMs))

        val summary = ProviderUsageSummary.of(listOf(mac, mini), nowMs)

        assertEquals(2, summary.connected)
        assertEquals(2, summary.overusing)
    }
}
