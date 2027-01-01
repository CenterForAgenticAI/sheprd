package org.sheprd.remote.ui.workspaces

import android.app.Application
import android.provider.Settings
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.preferencesOf
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.DemoData
import org.sheprd.model.WorktreeSort
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.account.TabChrome
import org.sheprd.remote.ui.chat.component.awaits
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w384dp-h800dp-xhdpi")
class WorktreeSortTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    private class TestStore(initial: Preferences = preferencesOf()) : DataStore<Preferences> {
        override val data = MutableStateFlow(initial)
        var failWrites = false

        override suspend fun updateData(transform: suspend (Preferences) -> Preferences): Preferences {
            val next = transform(data.value)
            if (failWrites) throw IOException("Disk full")
            data.value = next
            return next
        }
    }

    private var width by mutableStateOf(384.dp)

    private fun show(store: TestStore): FleetController {
        val context = compose.activity.application
        Settings.Global.putFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        val fleet = FleetController(context, AppRepository(context, store)).apply { startDemo() }
        compose.setContent {
            SheprdTheme {
                CompositionLocalProvider(LocalTabChrome provides TabChrome(onOpenAccount = {})) {
                    Surface(Modifier.width(width)) {
                        WorkspacesScreen(
                            fleet = fleet, onOpenChat = { _, _ -> }, onOpenTerm = { _, _ -> },
                            onOpenWorkspace = {}, onOpenComputer = {}, onOpenAutomations = {},
                            onNewProject = {}, onNewWorkspace = { _, _ -> },
                        )
                    }
                }
            }
        }
        return fleet
    }

    private fun openSort() = compose.onNodeWithContentDescription("Sort worktrees, Default Order").performClick()

    @Test fun failedSaveKeepsTheOrderAndRetryChangesOnlyTheSortKey() {
        val initial = preferencesOf(
            stringPreferencesKey("github_token") to "enc:v1:opaque",
            stringPreferencesKey("github_refresh_token") to "enc:v1:unreadable",
            stringPreferencesKey("agent_sort") to "RECENT",
        )
        val store = TestStore(initial).apply { failWrites = true }
        val fleet = show(store)
        openSort()
        compose.onNodeWithText("Last Updated").performClick()
        compose.awaits { fleet.state.value.notice != null }
        assertEquals("Couldn’t save the worktree order. Try again.", fleet.state.value.notice)
        assertEquals(initial, store.data.value)
        assertEquals(WorktreeSort.STANDARD, fleet.settings.value.worktreeSort)

        store.failWrites = false
        openSort()
        compose.onNodeWithText("Last Updated").performClick()
        compose.awaits { fleet.settings.value.worktreeSort == WorktreeSort.UPDATED }
        compose.onNodeWithContentDescription("Sort worktrees, Last Updated").assertIsDisplayed()
        val expected = initial.toMutablePreferences().apply { this[stringPreferencesKey("worktree_sort")] = "UPDATED" }
        assertEquals(expected, store.data.value)
    }

    @Test fun narrowHeadersKeepSearchEditableAndMoveActionsIntoTheSortMenu() {
        show(TestStore())
        for (dp in listOf(240, 280, 320, 384)) {
            compose.runOnIdle { width = dp.dp }
            val search = compose.onNode(hasSetTextAction())
            search.assertWidthIsAtLeast(48.dp).performClick().assertIsFocused()
            search.performTextInput("legend")
            compose.onNodeWithText("chart legend").assertIsDisplayed()
            compose.onNodeWithText("main").assertDoesNotExist()
            search.performTextClearance()
        }
        compose.onNodeWithContentDescription("Collapse all computers").assertIsDisplayed()
        compose.runOnIdle { width = 240.dp }
        openSort()
        compose.onNodeWithText("Last Updated").assertIsDisplayed()
        compose.onNodeWithText("Collapse all computers").performClick()
        openSort()
        compose.onNodeWithText("Expand all computers").assertIsDisplayed()
        compose.onNodeWithText("Needs you").performClick()
        compose.onNodeWithContentDescription("Clear Needs you filter").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w320dp-h700dp-xhdpi")
    fun compactMenuRestoresFailedCollapseAndPreservesHiddenComputersOnRetry() {
        val collapsed = stringSetPreferencesKey("collapsed_computers")
        val initial = preferencesOf(collapsed to setOf("hidden"))
        val store = TestStore(initial).apply { failWrites = true }
        val fleet = show(store)
        compose.onNodeWithText("chart legend").assertIsDisplayed()
        compose.shoot("compact-after")
        openSort()
        compose.onNodeWithText("Collapse all computers").performClick()
        compose.awaits { fleet.state.value.notice != null }
        compose.onNodeWithText("chart legend").assertIsDisplayed()
        assertEquals(initial, store.data.value)

        store.failWrites = false
        openSort()
        compose.onNodeWithText("Collapse all computers").performClick()
        val expected = setOf("hidden") + DemoData.computers.map { it.device }
        compose.awaits { fleet.settings.value.collapsedComputers == expected }
        assertEquals(preferencesOf(collapsed to expected), store.data.value)
    }
}
