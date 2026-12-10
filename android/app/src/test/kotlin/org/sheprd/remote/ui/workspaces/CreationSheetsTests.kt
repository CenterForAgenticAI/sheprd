package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Computer
import org.sheprd.model.Fingerprint
import org.sheprd.model.NewOptions
import org.sheprd.model.RecentWorkspace
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState

class CreationSheetsTests {
    @Test
    fun shortensHomePrefixes() {
        assertEquals("~/code/agent-launcher", FolderPaths.shorten("/Users/penso/code/agent-launcher"))
        assertEquals("~/projects/sheprd", FolderPaths.shorten("/home/dev/projects/sheprd/"))
        assertEquals("/opt/repos/demo", FolderPaths.shorten("/opt/repos/demo"))
    }

    @Test
    fun classifiesPrimaryProjectsAndLinkedWorktrees() {
        val repo = FolderPaths.describe("/Users/penso/code/agent-launcher")
        assertEquals("agent-launcher", repo.name)
        assertEquals("~/code/agent-launcher", repo.shortPath)
        assertFalse(repo.isWorktree)
        assertNull(repo.worktreeRepo)

        val herdrWt = FolderPaths.describe(
            "/Users/penso/.herdr/worktrees/herdr-gpui/agent-1255-bug-agentend-messagesending-fbd6e3d9",
        )
        assertTrue(herdrWt.isWorktree)
        assertEquals("herdr-gpui", herdrWt.worktreeRepo)
        assertEquals("agent-1255-bug-agentend-messagesending-fbd6e3d9", herdrWt.name)

        val flatHerdrWt = FolderPaths.describe(
            "/Users/penso/.herdr/worktrees/moltis-1254-stable-tool-call-hook-id",
        )
        assertTrue(flatHerdrWt.isWorktree)
        assertNull(flatHerdrWt.worktreeRepo)

        val longAgentSlug = FolderPaths.describe(
            "/tmp/wt/agent-moltis-064r-fix-oauth-pkce-popup-e2e-flake-e1e8d14f",
        )
        assertTrue(longAgentSlug.isWorktree)
    }

    @Test
    fun defaultFolderPrefersCleanProjectOverWorktreeSlugs() {
        val opts = NewOptions(
            recent = listOf(
                "/Users/penso/.herdr/worktrees/herdr-gpui/agent-1255-bug-very-long-worktree-slug-fbd6e3d9",
                "/Users/penso/code/agent-launcher",
            ),
            roots = listOf(
                NewOptions.Root(path = "/Users/penso/code", folders = listOf("/Users/penso/code/moltis-ui")),
            ),
        )
        assertEquals("/Users/penso/code/agent-launcher", FolderPaths.defaultFolder(opts))

        val onlyWorktreesInRecent = NewOptions(
            recent = listOf("/Users/penso/.herdr/worktrees/herdr-gpui/worktree-green-meadow-54ab"),
            roots = listOf(
                NewOptions.Root(path = "/Users/penso/code", folders = listOf("/Users/penso/code/moltis-ui")),
            ),
        )
        assertEquals("/Users/penso/code/moltis-ui", FolderPaths.defaultFolder(onlyWorktreesInRecent))
    }

    private fun machine(device: String, status: MachineLinkState) = MachineState(
        Computer(
            device = device,
            name = device,
            origins = listOf("https://10.0.0.2:7443"),
            fingerprint = Fingerprint.parse("aa".repeat(32))!!,
        ),
        status = status,
    )

    @Test
    fun aNewWorkspaceStartsOnTheLastComputerUsed() {
        val recent = RecentWorkspace.Made("b", RecentWorkspace(folder = "/code/api", project = "api"))
        val online = listOf(machine("a", MachineLinkState.ONLINE), machine("b", MachineLinkState.ONLINE))
        assertEquals("b", defaultComputer(null, recent, online))
        assertEquals("a", defaultComputer("a", recent, online))
        assertEquals("a", defaultComputer(null, null, online))

        val lastOffline = listOf(machine("a", MachineLinkState.ONLINE), machine("b", MachineLinkState.OFFLINE))
        assertEquals("a", defaultComputer(null, recent, lastOffline))

        val launching = listOf(machine("a", MachineLinkState.CONNECTING), machine("b", MachineLinkState.CONNECTING))
        assertEquals("b", defaultComputer(null, recent, launching))
        assertEquals("", defaultComputer(null, recent, emptyList()))
    }

    @Test
    fun onAFreshLaunchTheLastComputerIsWaitedForButNotKeptOffline() {
        val recent = RecentWorkspace.Made("b", RecentWorkspace(folder = "/code/api", project = "api"))
        val another = machine("a", MachineLinkState.ONLINE)
        val connecting = listOf(another, machine("b", MachineLinkState.CONNECTING))
        assertEquals("b", defaultComputer(null, recent, connecting, waits = true))
        assertEquals("a", defaultComputer(null, recent, connecting, waits = false))

        val offline = listOf(another, machine("b", MachineLinkState.OFFLINE))
        assertEquals("a", defaultComputer(null, recent, offline, waits = true))
    }
}
