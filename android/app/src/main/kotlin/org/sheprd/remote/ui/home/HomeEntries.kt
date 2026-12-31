package org.sheprd.remote.ui.home

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatRowState
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.HomeRow

/** One item of Home's list: an agent's row, or a line under a caller's. */
internal sealed interface HomeEntry {
    val key: String

    /** [ofCaller] when it is a managed agent's question, shown in full under its caller. */
    data class Row(val row: HomeRow, val ofCaller: Boolean = false) : HomeEntry {
        override val key: String get() = row.id
    }

    data class Worker(val item: ChatItem, val caller: ChatItem, val first: Boolean, val continues: Boolean) : HomeEntry {
        // As its own row would have, so one that leaves its caller slides there.
        override val key: String get() = HomeRow.Chat(item).id
    }

    data class Fold(val caller: HomeRow.Chat, val count: Int, val latest: ChatItem, val expanded: Boolean) : HomeEntry {
        override val key: String get() = "workers:${caller.id}"
    }
}

/** Only reported workers fold. Keep questions actionable and all other work visible. */
internal fun homeEntries(rows: List<HomeRow>, expanded: Set<String> = emptySet()): List<HomeEntry> = buildList {
    val now = System.currentTimeMillis()
    for (row in rows) {
        add(HomeEntry.Row(row))
        val caller = (row as? HomeRow.Chat)?.item ?: continue
        if (caller.workers.isEmpty()) continue
        val (asking, lines) = caller.workers.partition { it.question != null }
        val (reported, live) = lines.partition { ChatRowStatus.worker(it.chat, now).state == ChatRowState.REPORTED }
        fun appendLines(items: List<ChatItem>) {
            items.forEachIndexed { i, item ->
                add(HomeEntry.Worker(item, caller, first = i == 0, continues = i < items.lastIndex))
            }
        }
        appendLines(live)
        val latest = reported.maxByOrNull { it.chat.summary?.lastTurnEndedMs ?: 0L }
        if (latest != null) {
            val open = row.id in expanded
            add(HomeEntry.Fold(row, reported.size, latest, open))
            if (open) appendLines(reported)
        }
        asking.forEach { add(HomeEntry.Row(HomeRow.Chat(it), ofCaller = true)) }
    }
}

/** How a card meets what is above or below it, by its corners there. */
internal enum class RowEdge(val radius: Dp) {
    /** The end of a group. */
    OUTER(20.dp),

    /** Another row of the group, across a hairline gap. */
    NEAR(4.dp),

    /** A caller and its lines, which are one card. */
    JOINED(0.dp),
}

internal data class GroupRowShape(val top: RowEdge, val bottom: RowEdge) {
    val shape: RoundedCornerShape
        get() = RoundedCornerShape(topStart = top.radius, topEnd = top.radius, bottomStart = bottom.radius, bottomEnd = bottom.radius)

    /** The room under the card. */
    val gap: Dp get() = if (bottom == RowEdge.NEAR) 2.dp else 0.dp
}

internal fun groupRowShape(entries: List<HomeEntry>, index: Int) =
    GroupRowShape(edge(entries.getOrNull(index - 1), entries[index]), edge(entries[index], entries.getOrNull(index + 1)))

private fun edge(above: HomeEntry?, below: HomeEntry?): RowEdge = when {
    above == null || below == null || above.isQuestion || below.isQuestion -> RowEdge.OUTER
    below !is HomeEntry.Row -> RowEdge.JOINED
    else -> RowEdge.NEAR
}

/** A question's card stands apart from the group. */
private val HomeEntry.isQuestion: Boolean
    get() = this is HomeEntry.Row && row is HomeRow.Chat && row.item.question != null

/** The workers started since the list last changed, whose lines draw themselves in; none in a list just opened. */
@Composable
internal fun rememberArrivals(entries: List<HomeEntry>): Set<String> {
    val listed = remember { arrayOfNulls<Set<String>>(1) }
    val keys = remember(entries) { entries.mapTo(mutableSetOf()) { it.key } }
    return remember(keys) {
        val before = listed[0]
        listed[0] = keys
        if (before.isNullOrEmpty()) emptySet()
        else entries.filterIsInstance<HomeEntry.Worker>().mapTo(mutableSetOf()) { it.key } - before
    }
}
