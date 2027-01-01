package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class RecentFoldersTests {
    private fun workspace(cwd: String, at: Long?, repository: String? = null, linked: Boolean = false) = Home.Workspace(
        id = cwd,
        label = cwd,
        cwd = cwd,
        worktree = repository?.let { Home.Worktree("/code/$it/.git", it, linked) },
        chats = listOf(Home.ChatRow(pane = cwd, tab = cwd, title = "", summary = Home.Summary(lastTurnEndedMs = at))),
    )

    private fun recent(
        workspaces: List<Home.Workspace>,
        roots: List<String> = emptyList(),
        made: RecentWorkspace? = null,
        own: RecentWorkspace? = null,
    ): List<String> = Home(
        computer = "c", fingerprint = "f", connected = true, waiting = 0, workspaces = workspaces, recentWorkspace = made,
    ).recentFolders(NewOptions(recent = workspaces.map { it.cwd }, roots = listOf(NewOptions.Root("/code", roots))), own)

    @Test
    fun lastUpdatedOrdersCheckoutsByActivityAndKeepsTiesStable() {
        val main = workspace("/code/api", 20, "api")
        val active = workspace("/wt/active", 10, "api", linked = true).copy(
            chats = listOf(Home.ChatRow(pane = "p", tab = "t", title = "", summary = Home.Summary(turnStartedMs = 40, lastTurnEndedMs = 10))),
        )
        fun terminal(name: String, primary: Long, split: Long) = workspace(name, null, "api", linked = true).copy(
            terminals = listOf(Home.TerminalRow(
                tab = name, label = name, agent = Home.TerminalRow.DetectedAgent(changedMs = primary),
                panes = listOf(Home.TerminalRow.Pane(pane = "p", agent = Home.TerminalRow.DetectedAgent(changedMs = split))),
            )),
        )
        val rows = listOf(
            main, workspace("z", null), terminal("split", 1, 50), workspace("tie", 20),
            active, workspace("a", null), terminal("primary", 30, 2),
        )
        assertEquals(rows, WorktreeSort.STANDARD.ordered(rows))
        assertEquals(
            listOf("split", "/wt/active", "primary", "/code/api", "tie", "z", "a"),
            WorktreeSort.UPDATED.ordered(rows).map { it.id },
        )
    }

    @Test
    fun theLastWorkedInComesFirstAndTheUnknownIsLeftOut() {
        val open = listOf(workspace("/code/a", 1), workspace("/code/b", 3), workspace("/code/c", null))
        assertEquals(listOf("/code/b", "/code/a"), recent(open))
    }

    @Test
    fun worktreesCountForTheirRepositoryOnce() {
        val open = listOf(
            workspace("/code/web", 5),
            workspace("/wt/one", 9, "api", linked = true),
            workspace("/wt/two", 2, "api", linked = true),
        )
        assertEquals(listOf("/code/api", "/code/web"), recent(open, listOf("/code/api")))
    }

    @Test
    fun aWorktreeOfARepositoryNotOfferedIsLeftOut() {
        assertEquals(emptyList<String>(), recent(listOf(workspace("/wt/one", 9, "api", linked = true))))
    }

    @Test
    fun anotherRepositoryOfTheSameNameIsNotCredited() {
        val worktree = workspace("/wt/one", 9).copy(worktree = Home.Worktree("/old/api/.git", "api", true))
        assertEquals(emptyList<String>(), recent(listOf(worktree), listOf("/code/api")))
    }

    @Test
    fun thePhonesOwnLastWorkspaceCountsWhenTheComputerTellsNone() {
        val own = RecentWorkspace("/code/api", updatedMs = 7)
        assertEquals(
            listOf("/code/api", "/code/web"),
            recent(listOf(workspace("/code/web", 5)), listOf("/code/api"), own = own),
        )
    }

    @Test
    fun onlyTheLaterSavedWorkspaceCounts() {
        val roots = listOf("/code/a", "/code/b")
        fun saved(folder: String, at: Long) = RecentWorkspace(folder, updatedMs = at)
        assertEquals(listOf("/code/b"), recent(emptyList(), roots, saved("/code/b", 9), saved("/code/a", 7)))
        assertEquals(listOf("/code/a"), recent(emptyList(), roots, saved("/code/b", 7), saved("/code/a", 9)))
    }

    @Test
    fun theLastWorkspaceMadeCounts() {
        val made = RecentWorkspace("/code/api", updatedMs = 7)
        assertEquals(listOf("/code/api", "/code/web"), recent(listOf(workspace("/code/web", 5)), listOf("/code/api"), made))
    }

    @Test
    fun onlyAFewAreListed() {
        assertEquals((9 downTo 5).map { "/code/$it" }, recent((1..9).map { workspace("/code/$it", it.toLong()) }))
    }
}
