package org.sheprd.remote.ui.chat.component

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import org.sheprd.luau.Align

/** How an element takes a row's width. */
internal enum class Fit {
    /** Its natural width. */
    NATURAL,

    /** Its natural width, or less down to its longest word when the row is full. */
    YIELDS,

    /** What the others leave, and [GROWS_FROM] at least. */
    GROWS,

    /** As [GROWS], from its natural width: a tile among tiles. */
    TILE,

    /** What the others leave, and nothing when there is none. */
    SPACER,
    ;

    val fills: Boolean get() = this == GROWS || this == TILE || this == SPACER
}

private val GROWS_FROM = 120.dp

/**
 * A component's row on a phone. It stays on one line while its elements fit,
 * as on the desktop; a row pushed apart by a spacer then narrows its texts,
 * and any other wraps to more lines, rather than run past the edge.
 * [even] gives a line's elements one height, as tiles have.
 */
@Composable
internal fun ElementRow(fits: List<Fit>, gap: Dp, align: Align, modifier: Modifier = Modifier, even: Boolean = false, content: @Composable () -> Unit) {
    Layout(content, modifier, ElementRowPolicy(fits, gap, align, even))
}

private data class ElementRowPolicy(val fits: List<Fit>, val gap: Dp, val align: Align, val even: Boolean) : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val gapPx = gap.roundToPx()
        val most = constraints.maxWidth
        val widths = IntArray(measurables.size) { natural(measurables[it], fits[it], GROWS_FROM.roundToPx(), most) }
        val lines = lines(measurables, widths, gapPx, most)
        val placed = lines.map { line ->
            stretch(line, widths, gapPx, most)
            val tall = if (even) line.maxOf { measurables[it].maxIntrinsicHeight(widths[it]) } else 0
            line.map { index ->
                val fixed = fits[index].fills
                measurables[index].measure(Constraints(if (fixed) widths[index] else 0, widths[index], tall))
            }
        }
        val filled = constraints.hasBoundedWidth && fits.any { it.fills }
        val widest = placed.maxOfOrNull { line -> line.sumOf { it.width } + gapPx * (line.size - 1) } ?: 0
        val width = constraints.constrainWidth(if (filled) most else widest)
        val heights = placed.map { line -> line.maxOfOrNull { it.height } ?: 0 }
        val height = constraints.constrainHeight(heights.sum() + gapPx * (lines.size - 1).coerceAtLeast(0))
        return layout(width, height) {
            var y = 0
            placed.forEachIndexed { row, line ->
                var x = 0
                for (item in line) {
                    val down = when (align) {
                        Align.START -> 0
                        Align.END -> heights[row] - item.height
                        Align.CENTER, Align.STRETCH -> (heights[row] - item.height) / 2
                    }
                    item.placeRelative(x, y + down)
                    x += item.width + gapPx
                }
                y += heights[row] + gapPx
            }
        }
    }

    /** Wrapped as far as it goes, which a table's column must leave room for. */
    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int =
        measurables.indices.maxOfOrNull { index ->
            if (fits[index] == Fit.NATURAL) measurables[index].maxIntrinsicWidth(height) else measurables[index].minIntrinsicWidth(height)
        } ?: 0

    private fun natural(item: IntrinsicMeasurable, fit: Fit, growsFrom: Int, most: Int): Int = when (fit) {
        Fit.SPACER -> 0
        Fit.GROWS -> maxOf(item.minIntrinsicWidth(Constraints.Infinity), growsFrom)
        Fit.NATURAL, Fit.YIELDS, Fit.TILE -> item.maxIntrinsicWidth(Constraints.Infinity)
    }.coerceAtMost(most)

    /** The elements of each line, after narrowing texts in [widths] when that keeps the row whole. */
    private fun lines(items: List<Measurable>, widths: IntArray, gap: Int, most: Int): List<List<Int>> {
        if (items.isEmpty()) return emptyList()
        val gaps = gap * (items.size - 1)
        val over = widths.sum() + gaps - most
        val whole = listOf(items.indices.toList())
        if (over <= 0 || most == Constraints.Infinity) return whole
        if (Fit.SPACER in fits) {
            val least = IntArray(items.size) {
                if (fits[it] == Fit.YIELDS) minOf(items[it].minIntrinsicWidth(Constraints.Infinity), widths[it]) else widths[it]
            }
            val give = widths.sum() - least.sum()
            if (give >= over) {
                for (index in widths.indices) {
                    val share = ((widths[index] - least[index]).toLong() * over + give - 1) / give
                    widths[index] -= share.toInt()
                }
                return whole
            }
        }
        return buildList {
            var line = mutableListOf<Int>()
            var used = 0
            for (index in items.indices) {
                if (line.isNotEmpty() && used + gap + widths[index] > most) {
                    add(line)
                    line = mutableListOf()
                    used = 0
                }
                used += widths[index] + if (line.isEmpty()) 0 else gap
                line.add(index)
            }
            add(line)
        }
    }

    /** Hands what [line] leaves to what fills a row: elements that grow first, then spacers. */
    private fun stretch(line: List<Int>, widths: IntArray, gap: Int, most: Int) {
        if (most == Constraints.Infinity) return
        val takers = line.filter { fits[it].fills && fits[it] != Fit.SPACER }.ifEmpty { line.filter { fits[it] == Fit.SPACER } }
        if (takers.isEmpty()) return
        val left = (most - line.sumOf { widths[it] } - gap * (line.size - 1)).coerceAtLeast(0)
        // Evenly between them all, rather than evenly on top of unequal widths.
        val total = left + takers.sumOf { widths[it] }
        val each = total / takers.size
        if (takers.all { widths[it] <= each }) {
            takers.forEachIndexed { index, taker -> widths[taker] = each + if (index < total % takers.size) 1 else 0 }
        } else {
            takers.forEach { widths[it] += left / takers.size }
        }
    }
}
