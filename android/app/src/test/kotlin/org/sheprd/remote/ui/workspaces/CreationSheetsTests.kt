package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.NewOptions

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
}
