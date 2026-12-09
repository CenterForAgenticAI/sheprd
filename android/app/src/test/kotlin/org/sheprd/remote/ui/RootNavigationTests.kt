package org.sheprd.remote.ui

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.ChangeScope
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.settings.SettingsPage

class RootNavigationTests {
    private val chat = DetailRoute.Chat(PaneKey("mac", "p1"), "Weather widget")
    private val workspace = WorkspaceKey("mac", "w1")

    private fun RootNavigation.roundTrip(): RootNavigation {
        val saved = with(RootNavigation.Saver) { SaverScope { true }.save(this@roundTrip) }!!
        return RootNavigation.Saver.restore(saved)!!
    }

    @Test
    fun `back pops pushed screens one at a time, then leaves the app from Home`() {
        val nav = RootNavigation()
        nav.push(DetailRoute.Workspace(workspace))
        nav.push(DetailRoute.Changes(workspace))
        nav.push(DetailRoute.Diff(workspace, "app/Widget.kt", ChangeScope.UNCOMMITTED))

        assertTrue(nav.back())
        assertEquals(DetailRoute.Changes(workspace), nav.front)
        assertTrue(nav.back())
        assertEquals(DetailRoute.Workspace(workspace), nav.front)
        assertTrue(nav.back())
        assertNull(nav.front)
        assertFalse(nav.canGoBack)
        assertFalse(nav.back())
    }

    @Test
    fun `back on another tab's root returns to Home before leaving`() {
        for (tab in listOf(RootTab.WORKSPACES, RootTab.GITHUB, RootTab.SETTINGS)) {
            val nav = RootNavigation()
            nav.selectTab(tab)
            assertTrue(nav.canGoBack)
            assertTrue(nav.back())
            assertEquals(RootTab.HOME, nav.tab)
            assertFalse(nav.back())
        }
    }

    @Test
    fun `back closes the pushed screen before switching tabs`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.GITHUB)
        nav.push(chat)
        assertTrue(nav.back())
        assertEquals(RootTab.GITHUB, nav.tab)
        assertNull(nav.front)
    }

    @Test
    fun `selecting the tab already shown asks it to scroll to its top`() {
        val nav = RootNavigation()
        assertTrue(nav.selectTab(RootTab.HOME))
        assertFalse(nav.selectTab(RootTab.SETTINGS))
        nav.settingsPage = SettingsPage.GITHUB
        assertTrue(nav.selectTab(RootTab.SETTINGS))
        assertEquals(SettingsPage.GITHUB, nav.settingsPage)
        nav.selectTab(RootTab.HOME)
        assertEquals(SettingsPage.HUB, nav.settingsPage)
    }

    @Test
    fun `the same route pushed twice gets distinct entries`() {
        val nav = RootNavigation()
        nav.push(chat)
        nav.push(DetailRoute.Workspace(workspace))
        nav.push(chat)
        assertEquals(3, nav.entries.map { it.stateKey }.distinct().size)
    }

    @Test
    fun `a saved stack restores every screen, tab, page and sheet`() {
        val nav = RootNavigation()
        nav.selectTab(RootTab.SETTINGS)
        nav.settingsPage = SettingsPage.RELAYS
        nav.push(chat)
        nav.push(DetailRoute.Diff(workspace, "a.kt", ChangeScope.BRANCH))
        nav.push(DetailRoute.PullRequest(GitHubPullSummary(owner = "o", repo = "r", number = 7, title = "Fix", url = "u")))
        nav.newWorkspaceTarget = "mac" to null
        nav.showVoice = true

        val restored = nav.roundTrip()

        assertEquals(RootTab.SETTINGS, restored.tab)
        assertEquals(SettingsPage.RELAYS, restored.settingsPage)
        assertEquals(nav.entries, restored.entries)
        assertEquals("mac" to null, restored.newWorkspaceTarget)
        assertTrue(restored.showVoice)
        assertFalse(restored.showPair)
    }

    @Test
    fun `a restored stack keeps numbering new entries after the saved ones`() {
        val nav = RootNavigation()
        nav.push(chat)
        val restored = nav.roundTrip()
        restored.push(chat)
        assertNotEquals(restored.entries[0].id, restored.entries[1].id)
    }

    @Test
    fun `state that no longer decodes starts at Home`() {
        val restored = RootNavigation.Saver.restore("{\"entries\":[{\"id\":1,\"route\":{\"type\":\"gone\"}}]}")!!
        assertEquals(RootTab.HOME, restored.tab)
        assertTrue(restored.entries.isEmpty())
    }
}
