package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.ProviderReading
import org.sheprd.model.UsageAgents
import org.sheprd.model.UsageFormat
import org.sheprd.model.UsageMetric
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSessionRow
import org.sheprd.model.UsageShare
import org.sheprd.model.UsageSummary
import org.sheprd.model.UsageWindow

private val InputColor = Color(0xFF5B8DEF)
private val CacheReadColor = Color(0xFF3FAF8C)
private val CacheWriteColor = Color(0xFFE0A93B)
private val OutputColor = Color(0xFFD96C8A)

@Composable
internal fun UsageCard(title: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (title != null) {
                Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            }
            content()
        }
    }
}

/** Each provider's tightest plan limit, scrolling sideways. */
@Composable
internal fun LimitsStrip(providers: List<ProviderReading>, nowMs: Long) {
    val tight = providers.mapNotNull { reading -> reading.tightestWindow?.let { reading to it } }
    if (tight.isEmpty()) return
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(horizontal = 16.dp)) {
        items(tight) { (reading, window) -> LimitTile(reading, window, nowMs) }
    }
}

@Composable
private fun LimitTile(reading: ProviderReading, window: UsageWindow, nowMs: Long) {
    val color = windowBarColor(window, nowMs, MaterialTheme.colorScheme.primary)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Card(
        modifier = Modifier.width(172.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(reading.name, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                Text(window.label, style = MaterialTheme.typography.labelSmall, color = muted, maxLines = 1)
            }
            Text("${window.percentLeft}% left", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, color = color)
            UsageMeterBar(fillPercent = window.clampedUsedPercent, paceMarkerPercent = window.pace(nowMs)?.expectedPercent, fillColor = color)
            val resets = window.resetsInSeconds(nowMs)?.takeIf { it > 0.0 }
            Text(
                resets?.let { "Resets in ${UsageWindow.countdown(it)}" } ?: " ",
                style = MaterialTheme.typography.labelSmall,
                color = muted,
            )
        }
    }
}

@Composable
internal fun HeadlineCard(summary: UsageSummary, metric: UsageMetric, range: UsageRange) {
    val totals = summary.totals
    val sessions = totals.sessions
    val machines = summary.hosts.size
    val across = "Across $sessions ${if (sessions == 1L) "session" else "sessions"} · $machines ${if (machines == 1) "machine" else "machines"}"
    UsageCard {
        Text(
            if (metric == UsageMetric.COST) "Estimated cost" else "Processed tokens",
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            formatMetric(metric, totals.value(metric)),
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.SemiBold,
        )
        Text(across, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        summary.change(metric)?.let { change ->
            Text(change.describe(range), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
internal fun ProvidersList(agents: List<UsageShare>, metric: UsageMetric) {
    if (agents.isEmpty()) return
    val sum = agents.sumOf { it.value(metric) }
    UsageCard(title = "Providers") {
        agents.forEach { share ->
            val other = if (metric == UsageMetric.COST) UsageMetric.TOKENS else UsageMetric.COST
            val percent = if (sum > 0.0) UsageFormat.percent(share.value(metric) / sum * 100.0) else "0%"
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ColorDot(agentColor(share.key), diameter = 10)
                Column(Modifier.weight(1f)) {
                    Text(UsageAgents.displayName(share.key), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        "$percent · ${secondaryValue(share, other)}",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(mainValue(share, metric), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

private fun mainValue(share: UsageShare, metric: UsageMetric): String =
    if (metric == UsageMetric.COST && !share.priced) "unpriced" else formatMetric(metric, share.value(metric))

private fun secondaryValue(share: UsageShare, metric: UsageMetric): String =
    if (metric == UsageMetric.COST && !share.priced) "unpriced" else formatMetric(metric, share.value(metric), compact = true)

@Composable
internal fun TotalsGrid(summary: UsageSummary) {
    val totals = summary.totals
    val tokens = totals.tokens
    val perUnit = if (summary.isHourly) "per active hour" else "per active day"
    val tiles = listOf(
        Triple("Processed tokens", UsageFormat.tokens(totals.processed), totals.processedPerActive?.let { "${UsageFormat.tokens(it)} $perUnit" }),
        Triple("Cache savings", UsageFormat.cost(totals.cacheSavings), totals.savingsMultiple?.let { "${UsageFormat.multiple(it)} what you paid" }),
        Triple("Cached input", UsageFormat.tokens(tokens.cacheRead), totals.cachedInputPercent?.let { "${UsageFormat.percent(it)} of input" }),
        Triple("Uncached input", UsageFormat.tokens(tokens.input), "${UsageFormat.tokens(tokens.cacheWrite)} written to cache"),
        Triple("Output", UsageFormat.tokens(tokens.output), "incl. ${UsageFormat.tokens(tokens.reasoning)} reasoning"),
        Triple("Unpriced", UsageFormat.tokens(totals.unpriced), "${UsageFormat.percent(totals.unpricedPercent ?: 0.0)} of tokens, excluded from cost"),
    )
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(2).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { (title, value, detail) ->
                    Card(
                        modifier = Modifier.weight(1f),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(title, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(value, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1)
                            Text(detail ?: " ", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CostByTypeCard(summary: UsageSummary) {
    val totals = summary.totals
    val cost = totals.cost
    val parts = listOf(
        Triple("Input", InputColor, cost.input),
        Triple("Cache read", CacheReadColor, cost.cacheRead),
        Triple("Cache write", CacheWriteColor, cost.cacheWrite),
        Triple("Output", OutputColor, cost.output),
    )
    UsageCard(title = "Cost by type") {
        StackedProportionBar(parts.map { it.second to it.third })
        FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            parts.forEach { (label, color, value) ->
                Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                    ColorDot(color)
                    Text("$label ${UsageFormat.costCompact(value)}", style = MaterialTheme.typography.labelSmall)
                }
            }
        }
        if (totals.fastCost > 0.0) {
            val premium = if (totals.fastPremium > 0.0) " · ${UsageFormat.cost(totals.fastPremium)} premium" else ""
            Text(
                "Fast mode ${UsageFormat.cost(totals.fastCost)}$premium",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** Models, machines, or projects: label, thin bar, tokens, and cost. */
@Composable
internal fun ShareListCard(title: String, shares: List<UsageShare>, metric: UsageMetric, colorByAgent: Boolean = false) {
    if (shares.isEmpty()) return
    val max = shares.maxOf { it.value(metric) }
    val primary = MaterialTheme.colorScheme.primary
    UsageCard(title = title) {
        shares.forEach { share ->
            val color = if (colorByAgent && share.agent != null) agentColor(share.agent) else primary
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(share.label, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Text(UsageFormat.tokens(share.tokens), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        if (share.priced) UsageFormat.costCompact(share.cost) else "unpriced",
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                ThinShareBar(if (max > 0.0) share.value(metric) / max else 0.0, color)
            }
        }
    }
}

@Composable
internal fun SessionsCard(sessions: List<UsageSessionRow>) {
    if (sessions.isEmpty()) return
    UsageCard(title = "Heaviest sessions") {
        sessions.forEach { session ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(session.displayTitle, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (session.subtitle.isNotEmpty()) {
                        Text(session.subtitle, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                Column(horizontalAlignment = Alignment.End) {
                    Text(UsageFormat.costCompact(session.cost), style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold)
                    Text(UsageFormat.tokens(session.tokens), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

@Composable
internal fun UsageFootnote() {
    Text(
        "Cost is estimated at API prices from each reply's model and token types; plans don't bill this way.",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 4.dp),
    )
}
