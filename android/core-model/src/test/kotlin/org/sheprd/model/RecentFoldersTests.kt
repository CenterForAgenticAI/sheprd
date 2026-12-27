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
    ): List<String> = Home(
        computer = "c", fingerprint = "f", connected = true, waiting = 0, workspaces = workspaces, recentWorkspace = made,
    ).recentFolders(NewOptions(recent = workspaces.map { it.cwd }, roots = listOf(NewOptions.Root("/code", roots))))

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
    fun theLastWorkspaceMadeCounts() {
        val made = RecentWorkspace("/code/api", updatedMs = 7)
        assertEquals(listOf("/code/api", "/code/web"), recent(listOf(workspace("/code/web", 5)), listOf("/code/api"), made))
    }

    @Test
    fun onlyAFewAreListed() {
        assertEquals((9 downTo 5).map { "/code/$it" }, recent((1..9).map { workspace("/code/$it", it.toLong()) }))
    }
}
