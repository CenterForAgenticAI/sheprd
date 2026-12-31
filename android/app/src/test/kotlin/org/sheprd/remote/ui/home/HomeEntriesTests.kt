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
    fun `the divider follows the last visible row of a reported group`() {
        val report = CatalogSamples.statusRows().last()
        val caller = HomeRow.Chat(item("lead", listOf(report)))
        val rows = listOf(caller, next)
        fun edges(entries: List<HomeEntry>) = entries.indices.map { groupRowShape(entries, it).bottom }

        assertEquals(listOf(RowEdge.JOINED, RowEdge.DIVIDER, RowEdge.OUTER), edges(homeEntries(rows)))
        assertEquals(
            listOf(RowEdge.JOINED, RowEdge.JOINED, RowEdge.DIVIDER, RowEdge.OUTER),
            edges(homeEntries(rows, setOf(caller.id))),
        )
        assertEquals(0.dp, RowEdge.DIVIDER.radius)
    }

    @Test
    fun `only reports fold and the disclosure keeps its place and latest time`() {
        val samples = CatalogSamples.statusRows()
        val latest = samples.first { it.chat.unread == true && it.chat.summary?.standing == Home.Standing.IDLE }
        val older = samples.last()
        val running = samples.first { (it.chat.summary?.running ?: 0) > 0 }
        val question = requireNotNull(CatalogSamples.askingChat())
        val live = caller(4).item.workers + running
        val caller = HomeRow.Chat(item("lead", live + listOf(latest, older, question)))
        val closed = homeEntries(listOf(caller))
        assertEquals(live, closed.filterIsInstance<HomeEntry.Worker>().map { it.item })
        assertEquals(HomeEntry.Fold(caller, 2, latest, expanded = false), closed[1 + live.size])
        assertEquals(HomeEntry.Row(HomeRow.Chat(question), ofCaller = true), closed.last())

        val open = homeEntries(listOf(caller), setOf(caller.id))
        assertEquals(HomeEntry.Fold(caller, 2, latest, expanded = true), open[1 + live.size])
        val reports = open.filterIsInstance<HomeEntry.Worker>().drop(live.size)
        assertEquals(listOf(latest, older), reports.map { it.item })
        assertEquals(listOf(true, false), reports.map { it.first })
        assertEquals(listOf(true, false), reports.map { it.continues })
        assertEquals(closed.last(), open.last())
    }

    @Test
    fun `a report without a timestamp folds but an idle worker without a report stays visible`() {
        val idle = item("idle")
        val done = item("done").let { it.copy(chat = it.chat.copy(status = Home.AgentStatus.DONE)) }
        val caller = HomeRow.Chat(item("lead", listOf(done, idle)))
        val entries = homeEntries(listOf(caller))
        assertEquals(HomeEntry.Worker(idle, caller.item, first = true, continues = false), entries[1])
        assertEquals(HomeEntry.Fold(caller, 1, done, expanded = false), entries.last())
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
