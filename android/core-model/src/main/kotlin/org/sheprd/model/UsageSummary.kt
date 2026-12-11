package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/**
 * Token and estimated cost activity on one computer's fleet, decoded from
 * `GET /api/v2/usage/activity?range=…&tz=…&host=…`. Times are Unix
 * milliseconds; costs are USD at API prices.
 */
@Serializable
data class UsageSummary(
    val range: String = UsageRange.DEFAULT.wire,
    val since: Long = 0L,
    val until: Long = 0L,
    val bucket: String = "day",
    val totals: UsageTotals = UsageTotals(),
    val previous: UsageTotals? = null,
    val series: List<UsageSeriesPoint> = emptyList(),
    val agents: List<UsageShare> = emptyList(),
    val models: List<UsageShare> = emptyList(),
    val hosts: List<UsageShare> = emptyList(),
    val projects: List<UsageShare> = emptyList(),
    val sessions: List<UsageSessionRow> = emptyList(),
    val machines: List<UsageMachine> = emptyList(),
) {
    val isHourly: Boolean
        get() = bucket == "hour"

    val isEmpty: Boolean
        get() = totals.processed <= 0L && totals.cost.total <= 0.0 && totals.sessions <= 0L

    /** Agent keys in stacking order: [agents] order first, then any agent only seen in [series]. */
    val agentOrder: List<String>
        get() {
            val ordered = LinkedHashSet<String>()
            agents.forEach { ordered += it.key }
            series.forEach { point -> point.agents.forEach { ordered += it.agent } }
            return ordered.toList()
        }

    /** The change in [metric] against [previous], or null when there is nothing to compare with. */
    fun change(metric: UsageMetric): UsageChange? {
        val before = previous ?: return null
        val now = totals.value(metric)
        val then = before.value(metric)
        if (then <= 0.0) return null
        return UsageChange((now - then) / then * 100.0)
    }
}

/** What the Cost and Tokens views measure. */
enum class UsageMetric { COST, TOKENS }

enum class UsageRange(val wire: String, val label: String) {
    DAY("24h", "24h"),
    WEEK("7d", "7d"),
    MONTH("30d", "30d"),
    QUARTER("90d", "90d"),
    ;

    companion object {
        val DEFAULT = MONTH

        fun of(wire: String): UsageRange? = entries.firstOrNull { it.wire == wire }
    }
}

@Serializable
data class UsageTotals(
    val tokens: UsageTokenCounts = UsageTokenCounts(),
    val processed: Long = 0L,
    val cost: UsageCostBreakdown = UsageCostBreakdown(),
    @SerialName("fast_cost") val fastCost: Double = 0.0,
    @SerialName("fast_premium") val fastPremium: Double = 0.0,
    @SerialName("cache_savings") val cacheSavings: Double = 0.0,
    val unpriced: Long = 0L,
    val sessions: Long = 0L,
    val active: Long = 0L,
) {
    fun value(metric: UsageMetric): Double = when (metric) {
        UsageMetric.COST -> cost.total
        UsageMetric.TOKENS -> processed.toDouble()
    }

    /** Processed tokens per active bucket (day, or hour on the 24h range). */
    val processedPerActive: Long?
        get() = if (active > 0L) processed / active else null

    /** Cache savings as a multiple of what was paid. */
    val savingsMultiple: Double?
        get() = if (cost.total > 0.0) cacheSavings / cost.total else null

    /** Cache reads as a share of all input (uncached + cache writes + cache reads), 0–100. */
    val cachedInputPercent: Double?
        get() {
            val all = tokens.input + tokens.cacheWrite + tokens.cacheRead
            return if (all > 0L) tokens.cacheRead * 100.0 / all else null
        }

    /** Unpriced tokens as a share of processed tokens, 0–100. */
    val unpricedPercent: Double?
        get() = if (processed > 0L) unpriced * 100.0 / processed else null
}

@Serializable
data class UsageTokenCounts(
    val input: Long = 0L,
    @SerialName("cache_write_5m") val cacheWrite5m: Long = 0L,
    @SerialName("cache_write_1h") val cacheWrite1h: Long = 0L,
    @SerialName("cache_read") val cacheRead: Long = 0L,
    val output: Long = 0L,
    val reasoning: Long = 0L,
) {
    val cacheWrite: Long
        get() = cacheWrite5m + cacheWrite1h
}

@Serializable
data class UsageCostBreakdown(
    val input: Double = 0.0,
    @SerialName("cache_write") val cacheWrite: Double = 0.0,
    @SerialName("cache_read") val cacheRead: Double = 0.0,
    val output: Double = 0.0,
) {
    val total: Double
        get() = input + cacheWrite + cacheRead + output
}

@Serializable
data class UsageSeriesPoint(
    val start: Long,
    val agents: List<UsageAgentAmount> = emptyList(),
) {
    fun total(metric: UsageMetric): Double = agents.sumOf { it.value(metric) }
}

@Serializable
data class UsageAgentAmount(
    val agent: String,
    val tokens: Long = 0L,
    val cost: Double = 0.0,
) {
    fun value(metric: UsageMetric): Double = when (metric) {
        UsageMetric.COST -> cost
        UsageMetric.TOKENS -> tokens.toDouble()
    }
}

/** One row of the agents, models, hosts, or projects breakdown. */
@Serializable
data class UsageShare(
    val key: String,
    val label: String = key,
    val agent: String? = null,
    val tokens: Long = 0L,
    val cost: Double = 0.0,
    val priced: Boolean = true,
) {
    fun value(metric: UsageMetric): Double = when (metric) {
        UsageMetric.COST -> cost
        UsageMetric.TOKENS -> tokens.toDouble()
    }
}

@Serializable
data class UsageSessionRow(
    val id: String,
    val title: String? = null,
    val agent: String? = null,
    val host: String? = null,
    val project: String? = null,
    @SerialName("started_at") val startedAt: Long? = null,
    @SerialName("updated_at") val updatedAt: Long? = null,
    val tokens: Long = 0L,
    val cost: Double = 0.0,
) {
    val displayTitle: String
        get() = title?.trim()?.takeIf { it.isNotEmpty() } ?: "Untitled"

    val subtitle: String
        get() = listOfNotNull(
            project?.takeIf { it.isNotBlank() },
            agent?.takeIf { it.isNotBlank() }?.let(UsageAgents::displayName),
        ).joinToString(" · ")
}

@Serializable
data class UsageMachine(
    val id: String,
    val label: String = id,
)

/** A percentage change against the previous period of the same length. */
data class UsageChange(val percent: Double) {
    fun describe(range: UsageRange): String = describe(range.label)

    /** `▲ 12% vs previous <periodLabel>`, `▼ …`, or no change. */
    fun describe(periodLabel: String): String {
        val rounded = kotlin.math.abs(percent).let { if (it >= 10.0) Math.round(it).toString() else UsageFormat.oneDecimal(it) }
        return when {
            rounded == "0" || rounded == "0.0" -> "No change vs previous $periodLabel"
            percent > 0.0 -> "▲ $rounded% vs previous $periodLabel"
            else -> "▼ $rounded% vs previous $periodLabel"
        }
    }
}
