package org.sheprd.model

/**
 * Adds up several computers' usage summaries into one, counting each machine
 * once. Computers sync traces with each other, so one machine's sessions can
 * appear in several computers' summaries; each machine is taken from the
 * computer that reports the most tokens for it, and a computer that also
 * reports machines owned elsewhere is read again for only its own machines,
 * one host-filtered read each. Mirrors iOS `UsageCombine`.
 */
object UsageCombine {
    /** What one computer adds to the combined summary. */
    sealed interface Part {
        /** Its whole summary: every machine in it is its own to count. */
        data object Whole : Part

        /** Only these machines, each read on its own with a host filter. */
        data class Hosts(val hosts: List<String>) : Part

        /** Nothing: every machine in it is counted from another computer. */
        data object Nothing : Part
    }

    /** The most shares a combined list keeps, as the server does. */
    const val MAX_SHARES = 24

    /** The most top sessions a combined summary keeps, as the server does. */
    const val TOP_SESSIONS = 8

    /** Each machine's host id and the device that counts it: the one reporting the most tokens for it, the earlier one on a tie. */
    fun owners(summaries: List<Pair<String, UsageSummary>>): Map<String, String> {
        val best = HashMap<String, Pair<String, Long>>()
        for ((device, summary) in summaries) {
            for (host in summary.hosts) {
                if (host.tokens <= 0L) continue
                val current = best[host.key]
                if (current != null && current.second >= host.tokens) continue
                best[host.key] = device to host.tokens
            }
        }
        return best.mapValues { it.value.first }
    }

    /** What [device]'s all-machines [summary] adds, given [owners]. */
    fun part(device: String, summary: UsageSummary, owners: Map<String, String>): Part {
        val used = summary.hosts.filter { it.tokens > 0L }.map { it.key }
        val owned = used.filter { owners[it] == device }
        return when {
            owned.size == used.size -> Part.Whole
            owned.isEmpty() -> Part.Nothing
            else -> Part.Hosts(owned)
        }
    }

    /** The sum of [summaries], which must not share machines; null for none. */
    fun merge(summaries: List<UsageSummary>): UsageSummary? {
        val latest = summaries.maxByOrNull { it.until } ?: return null
        if (summaries.size == 1) return latest
        val series = mergedSeries(summaries.map { it.series })
        val totals = summaries.map { it.totals }.reduce(::add)
            .copy(active = series.count { point -> point.agents.any { it.tokens > 0L } }.toLong())
        val previous = summaries.mapNotNull { it.previous }.takeIf { it.isNotEmpty() }?.let { list ->
            list.reduce(::add).copy(active = list.maxOf { it.active })
        }
        return UsageSummary(
            range = latest.range,
            since = series.firstOrNull()?.start ?: latest.since,
            until = latest.until,
            bucket = latest.bucket,
            totals = totals,
            previous = previous,
            series = series,
            agents = mergedShares(summaries.map { it.agents }),
            models = mergedShares(summaries.map { it.models }),
            hosts = mergedShares(summaries.map { it.hosts }),
            projects = mergedShares(summaries.map { it.projects }),
            sessions = mergedSessions(summaries.flatMap { it.sessions }),
            machines = summaries.flatMap { it.machines }.distinctBy { it.id },
        )
    }

    /** Totals summed, except the active bucket count, which cannot be summed across computers. */
    private fun add(a: UsageTotals, b: UsageTotals) = UsageTotals(
        tokens = UsageTokenCounts(
            input = a.tokens.input + b.tokens.input,
            cacheWrite5m = a.tokens.cacheWrite5m + b.tokens.cacheWrite5m,
            cacheWrite1h = a.tokens.cacheWrite1h + b.tokens.cacheWrite1h,
            cacheRead = a.tokens.cacheRead + b.tokens.cacheRead,
            output = a.tokens.output + b.tokens.output,
            reasoning = a.tokens.reasoning + b.tokens.reasoning,
        ),
        processed = a.processed + b.processed,
        cost = UsageCostBreakdown(
            input = a.cost.input + b.cost.input,
            cacheWrite = a.cost.cacheWrite + b.cost.cacheWrite,
            cacheRead = a.cost.cacheRead + b.cost.cacheRead,
            output = a.cost.output + b.cost.output,
        ),
        fastCost = a.fastCost + b.fastCost,
        fastPremium = a.fastPremium + b.fastPremium,
        cacheSavings = a.cacheSavings + b.cacheSavings,
        unpriced = a.unpriced + b.unpriced,
        sessions = a.sessions + b.sessions,
        active = a.active,
    )

    /**
     * Points summed by bucket start, keeping as many of the latest buckets as
     * the longest series has, so a computer read a bucket later than another
     * does not widen the range.
     */
    private fun mergedSeries(all: List<List<UsageSeriesPoint>>): List<UsageSeriesPoint> {
        val length = all.maxOfOrNull { it.size } ?: 0
        val byStart = sortedMapOf<Long, LinkedHashMap<String, UsageAgentAmount>>()
        for (series in all) {
            for (point in series) {
                val agents = byStart.getOrPut(point.start) { LinkedHashMap() }
                for (share in point.agents) {
                    val existing = agents[share.agent]
                    agents[share.agent] = existing?.copy(tokens = existing.tokens + share.tokens, cost = existing.cost + share.cost)
                        ?: share
                }
            }
        }
        return byStart.map { (start, agents) -> UsageSeriesPoint(start, agents.values.toList()) }.takeLast(length)
    }

    /** Shares summed by key, ordered as the server orders them. */
    private fun mergedShares(all: List<List<UsageShare>>): List<UsageShare> {
        val merged = LinkedHashMap<String, UsageShare>()
        for (share in all.flatten()) {
            val existing = merged[share.key]
            merged[share.key] = existing?.copy(
                tokens = existing.tokens + share.tokens,
                cost = existing.cost + share.cost,
                priced = existing.priced && share.priced,
                agent = existing.agent ?: share.agent,
            ) ?: share
        }
        return merged.values.filter { it.tokens > 0L }
            .sortedWith(compareByDescending<UsageShare> { it.cost }.thenByDescending { it.tokens }.thenBy { it.key })
            .take(MAX_SHARES)
    }

    /** The heaviest sessions, each once. */
    private fun mergedSessions(sessions: List<UsageSessionRow>): List<UsageSessionRow> =
        sessions.groupBy { it.id }.values.map { same -> same.maxBy { it.tokens } }
            .sortedWith(compareByDescending<UsageSessionRow> { it.cost }.thenByDescending { it.tokens }.thenBy { it.id })
            .take(TOP_SESSIONS)
}
