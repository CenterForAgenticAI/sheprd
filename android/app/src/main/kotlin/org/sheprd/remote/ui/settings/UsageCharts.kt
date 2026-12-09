package org.sheprd.remote.ui.settings

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.UsageAgents
import org.sheprd.model.UsageFormat
import org.sheprd.model.UsageMetric
import org.sheprd.model.UsageSummary

/** The color for [agent] in charts and lists; unknown agents share a neutral tone. */
@Composable
internal fun agentColor(agent: String?): Color {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    return agent?.let { UsageAgents.colorArgb(it, dark) }?.let { Color(it) } ?: scheme.outline
}

/** Formats a value of [metric]: dollars or tokens. */
internal fun formatMetric(metric: UsageMetric, value: Double, compact: Boolean = false): String = when (metric) {
    UsageMetric.COST -> if (compact) UsageFormat.costCompact(value) else UsageFormat.cost(value)
    UsageMetric.TOKENS -> UsageFormat.tokens(value.toLong())
}

@Composable
internal fun ColorDot(color: Color, diameter: Int = 8) {
    Box(Modifier.size(diameter.dp).background(color, CircleShape))
}

/**
 * One bar per series point, stacked by agent. Tapping a bar shows its
 * per-agent values below the chart; tapping it again returns to the legend.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun UsageStackedBarChart(summary: UsageSummary, metric: UsageMetric) {
    val series = summary.series
    val order = remember(summary) { summary.agentOrder }
    val colors = order.associateWith { agentColor(it) }
    var selected by remember(summary, metric) { mutableStateOf<Int?>(null) }
    val maxTotal = remember(summary, metric) { series.maxOfOrNull { it.total(metric) } ?: 0.0 }
    val track = MaterialTheme.colorScheme.surfaceVariant
    val label = MaterialTheme.typography.labelSmall
    val muted = MaterialTheme.colorScheme.onSurfaceVariant

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(150.dp)
                .semantics { contentDescription = "Usage over time, ${series.size} bars. Tap a bar for details." }
                .pointerInput(summary, metric) {
                    detectTapGestures { offset ->
                        if (series.isEmpty()) return@detectTapGestures
                        val slot = size.width.toFloat() / series.size
                        val index = (offset.x / slot).toInt().coerceIn(0, series.lastIndex)
                        selected = if (selected == index) null else index
                    }
                },
        ) {
            if (series.isEmpty()) return@Canvas
            val slot = size.width / series.size
            val gap = (slot * 0.25f).coerceAtMost(6.dp.toPx())
            val barWidth = (slot - gap).coerceAtLeast(1f)
            drawLine(track, Offset(0f, size.height - 0.5f), Offset(size.width, size.height - 0.5f), strokeWidth = 1f)
            if (maxTotal <= 0.0) return@Canvas
            series.forEachIndexed { index, point ->
                val dim = selected != null && selected != index
                var top = size.height
                val amounts = point.agents.associateBy { it.agent }
                for (agent in order) {
                    val value = amounts[agent]?.value(metric) ?: continue
                    if (value <= 0.0) continue
                    val height = (value / maxTotal * size.height).toFloat()
                    top -= height
                    val color = colors[agent] ?: track
                    drawRect(
                        color = if (dim) color.copy(alpha = 0.35f) else color,
                        topLeft = Offset(index * slot + gap / 2f, top),
                        size = Size(barWidth, height),
                    )
                }
            }
        }

        if (series.isNotEmpty()) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(UsageFormat.bucketLabel(series.first().start, summary.isHourly), style = label, color = muted)
                if (series.size > 1) {
                    Text(UsageFormat.bucketLabel(series.last().start, summary.isHourly), style = label, color = muted)
                }
            }
        }

        val point = selected?.let { series.getOrNull(it) }
        if (point != null) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(
                        UsageFormat.bucketDetail(point.start, summary.isHourly),
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(formatMetric(metric, point.total(metric)), style = MaterialTheme.typography.labelLarge)
                }
                if (point.agents.isEmpty()) {
                    Text("No activity", style = label, color = muted)
                }
                point.agents.sortedByDescending { it.value(metric) }.forEach { amount ->
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        ColorDot(colors[amount.agent] ?: agentColor(amount.agent))
                        Text(
                            UsageAgents.displayName(amount.agent),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(formatMetric(metric, amount.value(metric)), style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        } else if (order.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                order.forEach { agent ->
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                        ColorDot(colors[agent] ?: track)
                        Text(UsageAgents.displayName(agent), style = label, color = muted)
                    }
                }
            }
        }
    }
}

/** A single horizontal bar split into colored [parts] in proportion to their values. */
@Composable
internal fun StackedProportionBar(parts: List<Pair<Color, Double>>, height: Int = 10) {
    val track = MaterialTheme.colorScheme.surfaceVariant
    Canvas(Modifier.fillMaxWidth().height(height.dp)) {
        val radius = CornerRadius(size.height / 2f, size.height / 2f)
        drawRoundRect(track, size = size, cornerRadius = radius)
        val total = parts.sumOf { it.second.coerceAtLeast(0.0) }
        if (total <= 0.0) return@Canvas
        var x = 0f
        parts.forEach { (color, value) ->
            if (value <= 0.0) return@forEach
            val width = (value / total * size.width).toFloat()
            drawRect(color, topLeft = Offset(x, 0f), size = Size(width, size.height))
            x += width
        }
    }
}

/** A thin bar showing [fraction] (0–1) of the row's width. */
@Composable
internal fun ThinShareBar(fraction: Double, color: Color) {
    val track = MaterialTheme.colorScheme.surfaceVariant
    Canvas(Modifier.fillMaxWidth().height(4.dp)) {
        val radius = CornerRadius(size.height / 2f, size.height / 2f)
        drawRoundRect(track, size = size, cornerRadius = radius)
        val width = (fraction.coerceIn(0.0, 1.0) * size.width).toFloat()
        if (width > 0f) {
            drawRoundRect(color, size = Size(width.coerceAtLeast(size.height), size.height), cornerRadius = radius)
        }
    }
}
