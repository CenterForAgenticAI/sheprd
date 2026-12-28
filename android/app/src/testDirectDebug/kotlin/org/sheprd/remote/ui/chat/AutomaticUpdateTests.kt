package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.model.AutomaticUpdate
import org.sheprd.model.Queued
import org.sheprd.model.UpdateDigest
import org.sheprd.model.UpdateLine
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class AutomaticUpdateTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val update = AutomaticUpdate(
        "pull_requests",
        "#7: A check failed",
        news = listOf(AutomaticUpdate.News("acme/app#7", "https://github.com/acme/app/pull/7", listOf("A check failed"))),
    )

    @Test
    fun `a steered update opens to its news and then its whole text`() {
        val queued = Queued("q", "The whole text the agent gets", steered = true)
        compose.setContent { SheprdTheme { QueuedPromptRow(queued, {}, {}, update = update) } }
        compose.onNodeWithText("Open pull request").assertDoesNotExist()
        compose.onNodeWithText("#7: A check failed").performClick()
        compose.onNodeWithText("A check failed").assertExists()
        compose.onNodeWithText("Open pull request").assertExists()
        compose.onNodeWithText("Full text").performClick()
        compose.onNodeWithText("The whole text the agent gets").assertExists()
    }

    @Test
    fun `an update's line opens to its news and the ones gathered under it`() {
        val shown = mutableListOf<Boolean>()
        val line = UpdateLine(UpdateDigest("pull_requests", "passed", "#7 · 3 checks passed"), earlier = 2)
        compose.setContent { SheprdTheme { AutomaticUpdateLine(line, update, "The whole text", onRun = { shown += it }) } }
        compose.onNodeWithText("Show 2 earlier").assertDoesNotExist()
        compose.onNodeWithTag("update-line").performClick()
        compose.onNodeWithText("acme/app#7").assertExists()
        compose.onNodeWithText("Show 2 earlier").performClick()
        assertEquals(listOf(true), shown)
    }
}
