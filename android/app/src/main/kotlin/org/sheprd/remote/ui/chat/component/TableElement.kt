package org.sheprd.remote.ui.chat.component

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import org.sheprd.luau.Align
import org.sheprd.luau.Look
import org.sheprd.luau.Node
import org.sheprd.luau.TableRow
import org.sheprd.luau.TextScale
import org.sheprd.remote.ui.design.Tokens

private val CHECK = 18.dp

/** A column's width in text sizes: cells up to this stay whole, and longer words may break. */
private const val WHOLE = 5.5f
private const val WORD = 8.7f

/** What a column of long cells keeps in a table that scrolls anyway. */
private const val COMFORT = 9f

/**
 * A table that stays readable on a phone: short cells such as "#2101" or a
 * badge keep their width, long ones wrap between words, and when even that
 * does not fit the whole table scrolls sideways.
 */
@Composable
internal fun TableElement(table: Node.Table) {
    val look = LocalLook.current
    val checks = table.rows.any { it.selected != null }
    val titled = table.columns.any { it.title.isNotEmpty() }
    val scroll = rememberScrollState()
    val shade = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.16f)
    val policy = TablePolicy(
        tappable = List(if (titled) 1 else 0) { false } + table.rows.map { it.msg != null },
        shares = table.columns.map { it.width.toFloat() },
        check = if (checks) CHECK else null,
        inset = look.inset,
        above = if (look == Look.INSTRUMENT) Tokens.Space.s else Tokens.Space.m,
        text = TextScale.NORMAL.style.fontSize,
    )
    Layout(
        modifier = Modifier
            .fillMaxWidth()
            // Shows there is more to the side.
            .drawWithContent {
                drawContent()
                if (scroll.canScrollForward) {
                    val edge = Tokens.Space.m.toPx()
                    drawRect(Brush.horizontalGradient(listOf(Color.Transparent, shade), size.width - edge, size.width), Offset(size.width - edge, 0f), Size(edge, size.height))
                }
            }
            .horizontalScroll(scroll),
        measurePolicy = policy,
        content = {
            if (titled) {
                Box(if (look == Look.INSTRUMENT) Modifier.background(MaterialTheme.colorScheme.surfaceContainer) else Modifier)
                if (checks) Box(Modifier)
                table.columns.forEach { column ->
                    Text(
                        column.title,
                        style = TextScale.SMALL.style,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = column.align.text,
                        // Each row names its cells, so TalkBack does not stop here too.
                        modifier = Modifier.clearAndSetSemantics {},
                    )
                }
            }
            table.rows.forEachIndexed { index, row ->
                key(index) {
                    RowGround(table, row, lined = titled || index > 0)
                    if (checks) CheckMark(row.selected)
                    row.cells.forEachIndexed { column, cell ->
                        key(column) {
                            val quiet = if (interactive(cell)) Modifier else Modifier.clearAndSetSemantics {}
                            Box(quiet, contentAlignment = table.columns[column].align.box) { Element(if (cell is Node.Text) cell.copy(text = breakable(cell.text)) else cell, Axis.ROW) }
                        }
                    }
                }
            }
        },
    )
}

/** [text] that may also break after the joints of a long word, as "assigned-to-me" does on the desktop. */
internal fun breakable(text: String): String = text.replace(Regex("(?<=[\\p{L}\\p{N}])[-/_](?=[\\p{L}\\p{N}])"), "$0\u200B")

/** What a row sits on: its line, its tint while picked, and the whole of its tap and its words. */
@Composable
private fun RowGround(table: Node.Table, row: TableRow, lined: Boolean) {
    val msg = row.msg
    val send = LocalComponentActions.current.send
    val line = lineColor
    val picked = row.selected == true && LocalLook.current != Look.QUIET
    val tint = if (picked) MaterialTheme.colorScheme.primary.copy(alpha = 0.08f) else Color.Transparent
    val says = row.cells.mapIndexedNotNull { index, cell ->
        spoken(cell).takeIf { it.isNotEmpty() }?.let { listOf(table.columns[index].title, it).filter(String::isNotEmpty).joinToString(" ") }
    }.joinToString(", ")
    val selected = row.selected
    Box(
        Modifier
            .background(tint)
            .drawWithContent { if (lined) drawRect(line, size = Size(size.width, 1.dp.toPx())) }
            .then(
                when {
                    msg == null -> Modifier
                    selected != null -> Modifier.toggleable(selected, role = Role.Checkbox) { send(msg) }
                    else -> Modifier.clickable(role = Role.Button) { send(msg) }
                },
            )
            .semantics {
                contentDescription = says
                if (msg == null && selected != null) stateDescription = if (selected) "Selected" else "Not selected"
            },
    )
}

@Composable
private fun CheckMark(selected: Boolean?) {
    val shape = lookShape(Tokens.Space.xs)
    val on = selected == true
    Box(
        Modifier
            .size(CHECK)
            .clip(shape)
            .then(
                when {
                    selected == null -> Modifier
                    on -> Modifier.background(MaterialTheme.colorScheme.primary)
                    else -> Modifier.border(1.5.dp, MaterialTheme.colorScheme.onSurfaceVariant, shape)
                },
            ),
        contentAlignment = Alignment.Center,
    ) {
        if (on) Icon(Icons.Rounded.Check, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(Tokens.Icon.xs))
    }
}

private val Align.text: TextAlign
    get() = when (this) {
        Align.END -> TextAlign.End
        Align.CENTER -> TextAlign.Center
        Align.START, Align.STRETCH -> TextAlign.Start
    }

private val Align.box: Alignment
    get() = when (this) {
        Align.END -> Alignment.CenterEnd
        Align.CENTER -> Alignment.Center
        Align.START, Align.STRETCH -> Alignment.CenterStart
    }

/**
 * Lays out, row after row, a ground, a check box when there is a [check],
 * and the cells. Its least width is the width it scrolls in.
 */
private data class TablePolicy(
    /** Each row, and whether it takes a tap. */
    val tappable: List<Boolean>,
    val shares: List<Float>,
    val check: Dp?,
    val inset: Dp,
    val above: Dp,
    val text: TextUnit,
) : MeasurePolicy {
    private val before = if (check == null) 1 else 2
    private val stride = before + shares.size

    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val gap = (Tokens.Space.m + Tokens.Space.xxs).roundToPx()
        val side = inset.roundToPx()
        val checkPx = check?.roundToPx() ?: 0
        val lead = side + if (check == null) 0 else checkPx + gap
        val around = lead + side + gap * (shares.size - 1)
        val em = text.toPx()
        val room = (constraints.minWidth - around).coerceAtLeast(0)
        val columns = shares.indices.map { column ->
            val cells = tappable.indices.map { measurables[it * stride + before + column] }
            val natural = cells.maxOfOrNull { it.maxIntrinsicWidth(Constraints.Infinity) } ?: 0
            val floor = cells.maxOfOrNull { cell ->
                val whole = cell.maxIntrinsicWidth(Constraints.Infinity)
                if (whole <= em * WHOLE) whole else minOf(cell.minIntrinsicWidth(Constraints.Infinity), (em * WORD).toInt())
            } ?: 0
            ColumnRoom(floor, natural, shares[column])
        }
        val widths = columnWidths(columns, room, (em * COMFORT).toInt().coerceAtMost(constraints.minWidth / 2))
        val width = maxOf(constraints.minWidth, widths.sum() + around)

        val placed = tappable.indices.map { row ->
            val cells = shares.indices.map { column ->
                val cell = measurables[row * stride + before + column]
                // Cells fill their column, which aligns what they hold.
                cell.measure(Constraints.fixedWidth(widths[column]))
            }
            val least = if (tappable[row]) Tokens.Size.tapTargetAndroid.roundToPx() else 0
            val height = maxOf((cells.maxOfOrNull { it.height } ?: 0) + 2 * above.roundToPx(), least)
            val mark = check?.let { measurables[row * stride + 1].measure(Constraints(maxWidth = checkPx, maxHeight = checkPx)) }
            PlacedRow(measurables[row * stride].measure(Constraints.fixed(width, height)), mark, cells, height)
        }
        return layout(width, placed.sumOf { it.height }) {
            var y = 0
            for (row in placed) {
                row.ground.place(0, y)
                row.mark?.place(side, y + (row.height - row.mark.height) / 2)
                var x = lead
                row.cells.forEachIndexed { column, cell ->
                    cell.place(x, y + (row.height - cell.height) / 2)
                    x += widths[column] + gap
                }
                y += row.height
            }
        }
    }

    /** It scrolls in whatever room it gets. */
    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = 0
}

private class PlacedRow(val ground: Placeable, val mark: Placeable?, val cells: List<Placeable>, val height: Int)

/** A column's needs: the [floor] no cell breaks under, and the [natural] width nothing wraps at. */
internal data class ColumnRoom(val floor: Int, val natural: Int, val share: Float)

/**
 * The columns' widths in [room]. Each has its floor, then what is left goes
 * by share to those that would still wrap, then to all. With no room for the
 * floors the columns run past it, long cells with [comfort] to read in.
 */
internal fun columnWidths(columns: List<ColumnRoom>, room: Int, comfort: Int): List<Int> {
    if (columns.sumOf { it.floor } > room) return columns.map { maxOf(it.floor, minOf(it.natural, comfort)) }
    val widths = columns.map { it.floor.toFloat() }.toMutableList()
    var left = room - widths.sum()
    while (left > 0.5f) {
        val wrapping = columns.indices.filter { widths[it] < columns[it].natural }
        if (wrapping.isEmpty()) break
        val shares = wrapping.sumOf { columns[it].share.toDouble() }.toFloat()
        val each = left / shares
        for (index in wrapping) {
            val more = minOf(each * columns[index].share, columns[index].natural - widths[index])
            widths[index] += more
            left -= more
        }
    }
    val shares = columns.sumOf { it.share.toDouble() }.toFloat()
    return columns.indices.map { (widths[it] + left.coerceAtLeast(0f) * columns[it].share / shares).toInt() }
}
