package org.sheprd.remote.ui.home

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.model.ChatItem
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.design.WorkerFoldRow
import org.sheprd.remote.ui.design.WorkerRow
import org.sheprd.remote.ui.design.catalog.CatalogSamples

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h800dp-xhdpi")
class WorkerCardTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    @Test
    fun reportTimeAppearsOnceWithTheStatusMarkBeforeTheTitle() {
        val report = CatalogSamples.statusRows().last()
        compose.setContent {
            Column {
                WorkerFoldRow(1, report, expanded = true, onClick = {})
                WorkerRow(report, "Lead", first = true, continues = false, onClick = {})
            }
        }
        compose.onNodeWithText("Reported", substring = true, useUnmergedTree = true).assertIsDisplayed()
        val mark = compose.onNodeWithContentDescription("Reported", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val title = compose.onNodeWithText(report.chat.title, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        assertTrue(mark.right <= title.left)
    }

    @Test
    fun offlineWorkerOffersSelectionAndSummary() {
        val workspace = Home.Workspace(id = "w", label = "Forecast", cwd = "/forecast")
        fun item(name: String) = ChatItem(
            DemoData.studio, workspace, Home.ChatRow(pane = name, tab = name, title = name, status = Home.AgentStatus.IDLE),
        )
        val entry = HomeEntry.Worker(item("Review"), item("Lead"), first = true, continues = false)
        val actions = mutableListOf<String>()
        compose.setContent {
            WorkerCard(
                entry, groupRowShape(listOf(entry), 0), arrives = false, offline = true,
                onSelect = { actions.add("Select") }, onSummarize = { actions.add("Summarize") },
                onCopyLink = { actions.add("Copy chat link") },
                onOpenWorkspace = {}, onClick = {}, onManageLabels = {}, onToggleFavorite = {},
                onToggleRead = {}, onAskClose = {},
            )
        }
        compose.onNodeWithContentDescription("Offline", useUnmergedTree = true).assertIsDisplayed()
        for (action in listOf("Select", "Summarize", "Copy chat link")) {
            compose.onNodeWithText("Review").performTouchInput { longClick() }
            compose.onNodeWithText(action).performClick()
        }
        compose.runOnIdle { assertEquals(listOf("Select", "Summarize", "Copy chat link"), actions) }
    }
}
