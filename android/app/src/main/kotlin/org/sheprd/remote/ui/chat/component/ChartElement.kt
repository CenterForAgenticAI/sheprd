package org.sheprd.remote.ui.chat.component

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.math.BigDecimal
import java.math.RoundingMode
import org.sheprd.luau.ChartKind
import org.sheprd.luau.Look
import org.sheprd.luau.Node
import org.sheprd.luau.Point
import org.sheprd.luau.TextScale
import org.sheprd.remote.ui.design.Tokens

/** How tall columns and lines stand, without their words. */
private val PLOT = 120.dp
private val COLUMN = 56.dp

/** A chart, which TalkBack reads as its title and its points. */
@Composable
internal fun ChartElement(chart: Node.Chart) {
    // All zeros draw as empty bars, not as a division by zero.
    val peak = chart.points.maxOf { it.value }.takeIf { it > 0 } ?: 1.0
    Column(
        Modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = described(chart) },
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        chart.label?.let { Text(it, style = TextScale.SMALL.style, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        when (chart.kind) {
            ChartKind.BAR -> Bars(chart, peak)
            ChartKind.COLUMN, ChartKind.LINE -> Plot(chart, peak)
        }
    }
}

private fun described(chart: Node.Chart): String =
    (chart.label ?: "Chart") + ": " + chart.points.joinToString(", ") { "${it.label} ${written(it, chart.unit)}" }

@Composable
private fun Bars(chart: Node.Chart, peak: Double) {
    val instrument = LocalLook.current == Look.INSTRUMENT
    val shape = lookShape(3.dp)
    val text = TextScale.NORMAL.style
    // Large text leaves no room for words on both sides of a bar.
    val stacked = LocalDensity.current.fontScale >= 1.5f
    // As wide as the longest, so the bars start and end together.
    val widest = chart.points.maxOf { written(it, chart.unit).length }
    val values = with(LocalDensity.current) { text.fontSize.toDp() * 0.62f * widest }
    Column(verticalArrangement = Arrangement.spacedBy(if (instrument) Tokens.Space.xxs else Tokens.Space.s)) {
        chart.points.forEachIndexed { index, point ->
            key(index) {
                val name: @Composable (Modifier) -> Unit = {
                    Text(point.label, style = text, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = it)
                }
                val bar: @Composable (Modifier) -> Unit = {
                    Box(it.height(if (instrument) 12.dp else Tokens.Space.m).clip(shape).background(wash(0.09f))) {
                        Box(Modifier.fillMaxWidth((point.value / peak).toFloat()).fillMaxHeight().clip(shape).background(point.tone.fill))
                    }
                }
                val value: @Composable (Modifier) -> Unit = {
                    Text(written(point, chart.unit), style = text, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End, softWrap = false, modifier = it)
                }
                if (stacked) {
                    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                            name(Modifier.weight(1f))
                            value(Modifier)
                        }
                        bar(Modifier.fillMaxWidth())
                    }
                } else {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                        name(Modifier.weight(0.32f))
                        bar(Modifier.weight(0.68f))
                        value(Modifier.widthIn(min = values.coerceAtMost(120.dp)))
                    }
                }
            }
        }
    }
}

/**
 * Columns or a line, with each point's name under it, or only the first and
 * last when they would run into each other; the same goes for the values
 * over columns, where the highest is left.
 */
@Composable
private fun Plot(chart: Node.Chart, peak: Double) {
    val measurer = rememberTextMeasurer(cacheSize = chart.points.size * 2)
    val style = TextScale.SMALL.style
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val line = lineColor
    val colors = chart.points.map { it.tone.fill }
    val stroke = chart.tone.fill
    val round = if (LocalLook.current == Look.INSTRUMENT) 0.dp else 3.dp
    val words = with(LocalDensity.current) { style.lineHeight.toDp() }
    val height: Dp = PLOT + (words + Tokens.Space.xs) * 2
    Spacer(
        Modifier.fillMaxWidth().height(height).drawWithCache {
            val slot = size.width / chart.points.size
            fun measured(text: String, width: Float) =
                measurer.measure(text, style, TextOverflow.Ellipsis, softWrap = false, maxLines = 1, constraints = Constraints(maxWidth = width.toInt().coerceAtLeast(1)))
            val names = chart.points.map { measured(it.label, size.width) }
            val values = chart.points.map { measured(written(it, chart.unit), size.width) }
            val allNamed = names.all { it.size.width <= slot }
            val valued = chart.kind == ChartKind.COLUMN && values.all { it.size.width <= slot }
            val highest = chart.points.indices.maxBy { chart.points[it].value }
            val top = words.toPx() + Tokens.Space.xs.toPx()
            val base = top + PLOT.toPx()
            onDrawBehind {
                fun center(index: Int) = slot * (index + 0.5f)
                fun above(index: Int) = base - (PLOT.toPx() - 6.dp.toPx()) * (chart.points[index].value / peak).toFloat()

                if (chart.kind == ChartKind.COLUMN) {
                    val wide = minOf(slot * if (chart.points.size <= 12) 0.72f else 0.88f, COLUMN.toPx())
                    for (index in chart.points.indices) column(center(index), wide, above(index), base, round.toPx(), colors[index])
                } else {
                    trend(chart.points.indices.map { Offset(center(it), above(it) - 3.dp.toPx()) }, stroke)
                }
                drawLine(line, Offset(0f, base), Offset(size.width, base), 1.dp.toPx())

                for (index in if (valued) chart.points.indices.toList() else listOf(highest)) {
                    words(values[index], center(index), above(index) - Tokens.Space.s.toPx() - values[index].size.height, quiet)
                }
                val under = base + Tokens.Space.xs.toPx()
                if (allNamed) {
                    names.forEachIndexed { index, name -> words(name, center(index), under, quiet) }
                } else {
                    val half = (size.width / 2 - Tokens.Space.s.toPx()).coerceAtLeast(1f)
                    drawText(measured(chart.points.first().label, half), quiet, Offset(0f, under))
                    val last = measured(chart.points.last().label, half)
                    if (names.size > 1) drawText(last, quiet, Offset(size.width - last.size.width, under))
                }
            }
        },
    )
}

/** [text] centered on [x], kept inside the plot. */
private fun DrawScope.words(text: TextLayoutResult, x: Float, y: Float, color: Color) {
    val left = (x - text.size.width / 2f).coerceIn(0f, (size.width - text.size.width).coerceAtLeast(0f))
    drawText(text, color, Offset(left, y.coerceAtLeast(0f)))
}

private fun DrawScope.column(x: Float, wide: Float, top: Float, base: Float, round: Float, color: Color) {
    if (base - top < 0.5f) return
    val corner = CornerRadius(minOf(round, (base - top) / 2))
    val box = Rect(Offset(x - wide / 2, top), Size(wide, base - top))
    drawPath(Path().apply { addRoundRect(RoundRect(box, topLeft = corner, topRight = corner)) }, color)
}

private fun DrawScope.trend(points: List<Offset>, color: Color) {
    val path = Path()
    points.forEachIndexed { index, at -> if (index == 0) path.moveTo(at.x, at.y) else path.lineTo(at.x, at.y) }
    drawPath(path, color, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
    points.forEach { drawCircle(color, 3.dp.toPx(), it) }
}

/** A point's value as written, at most two decimals, with the chart's unit. */
internal fun written(point: Point, unit: String?): String {
    val number = plain(BigDecimal(point.value).setScale(2, RoundingMode.HALF_UP))
    return when {
        unit == null -> number
        unit.firstOrNull()?.isLetter() == true -> "$number $unit"
        else -> "$number$unit"
    }
}

/** [value] without an exponent or zeros that say nothing. */
internal fun plain(value: BigDecimal): String = if (value.signum() == 0) "0" else value.stripTrailingZeros().toPlainString()
