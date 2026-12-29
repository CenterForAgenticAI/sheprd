package org.sheprd.remote.ui.home

import org.sheprd.model.AgentSort
import org.sheprd.model.EdgeIndex
import org.sheprd.model.Home
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.design.EdgeIndexLabel

/** The key of a section's header in Home's list. */
internal fun sectionHeaderKey(section: AgentSort.Section): String = "header:${section.id}"

/**
 * Home's agent list as its edge index reads it: the marks to show, and for
 * each header and row its place in the list, which has [leading] items above
 * the first header, and what to call it. Folded sections show no rows.
 */
internal class HomeIndex(
    sections: List<AgentSort.Section>,
    isFolded: (AgentSort.Section) -> Boolean,
    leading: Int,
    recap: Boolean = false,
    entries: (AgentSort.Section) -> List<HomeEntry> = { homeEntries(it.items) },
) {
    val parts: List<EdgeIndex.Part>
    /** Keep Favorites and Needs you above the recap, even when folded. */
    val recapAfterSection = if (recap) sections.lastOrNull { it.id == "starred" || it.id == "needs_you" }?.id else null
    private val items = HashMap<String, Int>()
    private val labels = HashMap<String, EdgeIndexLabel>()

    init {
        var item = leading
        if (recap && recapAfterSection == null) item++
        parts = sections.map { section ->
            val header = sectionHeaderKey(section)
            val count = section.items.size
            items[header] = item++
            labels[header] = EdgeIndexLabel(section.title, if (count == 1) "1 agent" else "$count agents", status = null)
            val rows = if (isFolded(section)) emptyList() else entries(section)
            EdgeIndex.Part(
                target = header,
                title = section.title,
                // A caller's workers take their places but have no marks.
                rows = rows.mapNotNull { entry ->
                    items[entry.key] = item++
                    val row = (entry as? HomeEntry.Row)?.takeUnless { it.ofCaller }?.row ?: return@mapNotNull null
                    labels[row.id] = EdgeIndexLabel(section.title, row.indexTitle, row.indexStatus)
                    EdgeIndex.Row(row.id, row.indexStatus)
                },
            ).also { if (section.id == recapAfterSection) item++ }
        }
    }

    /** Whether the list is long enough to need the index, as on iOS. */
    val isUseful: Boolean = parts.sumOf { it.rows.size } >= INDEXED_FROM

    fun itemOf(target: String): Int? = items[target]

    fun labelOf(target: String): EdgeIndexLabel? = labels[target]

    private companion object {
        const val INDEXED_FROM = 12
    }
}

private val HomeRow.indexStatus: Home.AgentStatus
    get() = when {
        needsYou -> Home.AgentStatus.BLOCKED
        this is HomeRow.Chat -> item.chat.status
        this is HomeRow.AgentTerminal -> item.agent?.status ?: Home.AgentStatus.UNKNOWN
        else -> Home.AgentStatus.UNKNOWN
    }

private val HomeRow.indexTitle: String
    get() = when (this) {
        is HomeRow.Chat -> item.chat.title
        is HomeRow.AgentTerminal -> item.title
    }
