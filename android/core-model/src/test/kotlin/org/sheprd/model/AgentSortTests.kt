package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class AgentSortTests {
    private val workspace = Home.Workspace(id = "w", label = "Forecast", cwd = "/forecast")
    private fun chat(pane: String, status: Home.AgentStatus, favorite: Boolean = false) = ChatItem(
        DemoData.studio, workspace,
        Home.ChatRow(pane = pane, tab = pane, title = pane, status = status, favorite = favorite),
    )

    private val asking = chat("asking", Home.AgentStatus.BLOCKED)
    private val working = chat("working", Home.AgentStatus.WORKING)
    private val favorite = chat("favorite", Home.AgentStatus.BLOCKED, favorite = true)
    private val terminal = TerminalItem(
        DemoData.laptop, workspace,
        Home.TerminalRow(
            tab = "t", label = "Terminal",
            agent = Home.TerminalRow.DetectedAgent(name = "Claude", changedMs = 10L, favorite = true),
        ),
    )

    @Test
    fun favoritesComeFirstOnceInEverySortEvenWhenBlocked() {
        for (sort in AgentSort.entries) {
            val sections = AgentSort.organize(sort, listOf(favorite, working, asking), listOf(terminal))
            val first = sections.first()
            assertEquals("starred", first.id)
            assertEquals("Favorites", first.title)
            assertEquals(listOf(HomeRow.AgentTerminal(terminal), HomeRow.Chat(favorite)), first.items)
            val rest = sections.drop(1)
            assertEquals(listOf(HomeRow.Chat(asking), HomeRow.Chat(working)), rest.flatMap { it.items }.sortedBy { it.id })
            when (sort) {
                AgentSort.PRIORITY -> assertEquals(listOf("needs_you", "working"), rest.map { it.id })
                AgentSort.RECENT -> assertEquals("2", rest.single().countLabel)
                AgentSort.WORKSPACE, AgentSort.COMPUTER -> assertEquals(1, rest.size)
            }
        }
    }

    @Test
    fun emptySectionsAreOmitted() {
        for (sort in AgentSort.entries) {
            assertEquals("starred", AgentSort.organize(sort, listOf(favorite), emptyList()).single().id)
            assertEquals(listOf(HomeRow.Chat(asking)), AgentSort.organize(sort, listOf(asking), emptyList()).single().items)
        }
    }
}
