package org.sheprd.remote.ui.home

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.HomeRow
import org.sheprd.remote.ui.design.catalog.CatalogSamples

class HomeEntriesTests {
    private fun item(id: String, workers: List<ChatItem> = emptyList()): ChatItem {
        val chat = Home.ChatRow(pane = id, tab = id, title = id, status = Home.AgentStatus.IDLE)
        return ChatItem(CatalogSamples.studio, CatalogSamples.workspace(id, Home.AgentStatus.IDLE), chat, workers)
    }

    private fun caller(count: Int) = HomeRow.Chat(item("lead", List(count) { item("w$it") }))
    private val next = HomeRow.Chat(item("next"))

    @Test
    fun `workers join their caller as one card`() {
        val entries = homeEntries(listOf(caller(2), next))
        assertEquals(listOf(true, false), entries.filterIsInstance<HomeEntry.Worker>().map { it.continues })
        assertEquals(
            listOf(
                GroupRowShape(RowEdge.OUTER, RowEdge.JOINED),
                GroupRowShape(RowEdge.JOINED, RowEdge.JOINED),
                GroupRowShape(RowEdge.JOINED, RowEdge.DIVIDER),
                GroupRowShape(RowEdge.DIVIDER, RowEdge.OUTER),
            ),
            entries.indices.map { groupRowShape(entries, it) },
        )
    }

    @Test
    fun `a folded group has a flat divider only after the fold`() {
        val entries = homeEntries(listOf(caller(5), next))
        val edges = entries.indices.map { groupRowShape(entries, it).bottom }
        assertEquals(listOf(entries.lastIndex - 1), entries.indices.filter { edges[it] == RowEdge.DIVIDER })
        assertEquals(0.dp, RowEdge.DIVIDER.radius)
    }

    @Test
    fun `more than three fold until asked for`() {
        val caller = caller(5)
        assertEquals(HomeEntry.Fold(caller, hidden = 2), homeEntries(listOf(caller)).last())
        val open = homeEntries(listOf(caller), setOf(caller.id))
        assertEquals(5, open.count { it is HomeEntry.Worker })
        assertEquals(HomeEntry.Fold(caller, hidden = 0), open.last())
    }

    @Test
    fun `the index passes over workers but counts their places`() {
        val section = AgentSort.Section("recent", "Recent", listOf(caller(2), next))
        val index = HomeIndex(listOf(section), { false }, leading = 0)
        assertEquals(2, index.parts.single().rows.size)
        assertEquals(4, index.itemOf(next.id))
        assertEquals("2 agents", index.labelOf("header:recent")?.title)
    }
}
