package org.sheprd.model

import kotlin.math.abs

/** One LLM account, read on one or more computers. */
data class ProviderAccount(
    /** The reading shown for the account: the freshest one with numbers. */
    val reading: ProviderReading,
    /** Indexes, into the snapshots passed to [ProviderAccounts.merge], of the computers signed in to it; the first is the one [reading] came from. */
    val computers: List<Int>,
)

/**
 * Lists every LLM account across computers once, so an account signed in on
 * several computers is not repeated.
 */
object ProviderAccounts {
    /** Readings this much older than the freshest one for an account do not show it. */
    private const val STALE_MS = 15 * 60_000L

    /** Reset times this close apart belong to the same account. */
    private const val RESET_TOLERANCE_MS = 2 * 60_000L

    /**
     * What identifies the account behind a reading: the provider and email
     * when the provider reports one, otherwise the provider and the reset
     * times of its started windows, which the provider's server sets per account.
     */
    private data class Fingerprint(val provider: String, val email: String?, val resets: Map<String, Long>) {
        fun matches(other: Fingerprint): Boolean {
            if (provider != other.provider) return false
            if (email != null || other.email != null) return email == other.email
            if (resets.keys != other.resets.keys) return false
            return resets.all { (label, at) -> abs(at - other.resets.getValue(label)) <= RESET_TOLERANCE_MS }
        }
    }

    /** `null` when nothing identifies the account, so it is never merged. */
    private fun fingerprint(reading: ProviderReading): Fingerprint? {
        val email = reading.email?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
        if (email != null) return Fingerprint(reading.id, email, emptyMap())
        val resets = reading.windows
            .filter { it.clampedUsedPercent > 0.0 }
            .mapNotNull { window -> window.resetsAtMs?.let { window.label to it } }
            .toMap()
        if (resets.isEmpty()) return null
        return Fingerprint(reading.id, null, resets)
    }

    /** Whether [a] and [b] are readings of the same account. */
    fun sameAccount(a: ProviderReading, b: ProviderReading): Boolean {
        val left = fingerprint(a) ?: return false
        val right = fingerprint(b) ?: return false
        return left.matches(right)
    }

    /**
     * Every account once, in the order first seen. An account on several
     * computers shows the reading from the first computer about as fresh as
     * the freshest, preferring readings with numbers. Snapshots that are
     * missing or have usage turned off take no part.
     */
    fun merge(snapshots: List<ProviderUsage?>): List<ProviderAccount> {
        class Group(val print: Fingerprint?, val readings: MutableList<Pair<Int, ProviderReading>>)

        val groups = mutableListOf<Group>()
        snapshots.forEachIndexed { index, usage ->
            if (usage == null || !usage.enabled) return@forEachIndexed
            usage.providers.forEach { reading ->
                val print = fingerprint(reading)
                val group = print?.let { found -> groups.firstOrNull { it.print?.matches(found) == true } }
                if (group == null) {
                    groups += Group(print, mutableListOf(index to reading))
                } else if (group.readings.none { it.first == index }) {
                    group.readings += index to reading
                }
            }
        }
        return groups.map { group ->
            val shown = pick(group.readings, snapshots)
            ProviderAccount(
                reading = shown.second,
                computers = listOf(shown.first) + group.readings.map { it.first }.filter { it != shown.first },
            )
        }
    }

    /** [accounts] ordered so overusing and tightest limits come first, keeping their order on ties. */
    fun sorted(accounts: List<ProviderAccount>, nowMs: Long = System.currentTimeMillis()): List<ProviderAccount> =
        accounts.withIndex().sortedWith(
            compareByDescending<IndexedValue<ProviderAccount>> { it.value.reading.isOverusing(nowMs) }
                .thenByDescending { it.value.reading.urgency(nowMs) }
                .thenBy { it.index },
        ).map { it.value }

    private fun pick(
        readings: List<Pair<Int, ProviderReading>>,
        snapshots: List<ProviderUsage?>,
    ): Pair<Int, ProviderReading> {
        val candidates = readings.filter { it.second.hasNumbers }.ifEmpty { readings }
        fun updated(index: Int) = snapshots[index]?.updatedMs ?: 0L
        val freshest = candidates.maxOf { updated(it.first) }
        return candidates.first { updated(it.first) >= freshest - STALE_MS }
    }
}
