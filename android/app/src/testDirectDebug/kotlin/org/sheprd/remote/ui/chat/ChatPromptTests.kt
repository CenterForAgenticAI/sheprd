package org.sheprd.remote.ui.chat

import android.app.Application
import android.content.ClipboardManager
import androidx.compose.ui.test.click
import androidx.compose.ui.test.longClick
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ChatPromptTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test fun holdingAPromptOffersOneForkAlongsideCopy() {
        var forks = 0
        compose.setContent { ChatPrompt("Question", onFork = { forks++ }) }
        compose.onNodeWithText("Question").performTouchInput { longClick() }
        compose.onNodeWithText("Copy prompt").assertExists()
        compose.onNodeWithText("Fork from this prompt").performClick()
        compose.onNodeWithText("Fork from this prompt").assertDoesNotExist()
        assertEquals(1, forks)
    }

    @Test fun editingDoesNotForkThroughThePrompt() {
        var edits = 0
        var forks = 0
        compose.setContent { ChatPrompt("Question", onFork = { forks++ }, onEdit = { edits++ }) }
        compose.onNodeWithContentDescription("Prompt actions").performClick()
        compose.onNodeWithText("Fork from this prompt").assertExists()
        compose.onNodeWithText("Edit and rewind").performClick()
        assertEquals(1, edits)
        assertEquals(0, forks)
    }

    @Test fun forkIsAvailableByButtonAndAccessibilityAction() {
        var forks = 0
        compose.setContent { ChatPrompt("Question", onFork = { forks++ }) }
        val actions = compose.onNodeWithText("Question").fetchSemanticsNode().config[SemanticsActions.CustomActions]
        compose.runOnIdle { actions.single { it.label == "Fork from this prompt" }.action() }
        compose.onNodeWithContentDescription("Prompt actions").performClick()
        compose.onNodeWithText("Fork from this prompt").performClick()
        assertEquals(2, forks)
    }

    @Test fun onlyHoldingOffersToCopyTheWholePrompt() {
        val prompt = "Review this\n  and `that`"
        compose.setContent { ChatPrompt(prompt) }
        compose.onNodeWithContentDescription("Prompt actions").assertDoesNotExist()
        compose.onNodeWithText(prompt).performTouchInput { click() }
        compose.onNodeWithText("Copy prompt").assertDoesNotExist()

        compose.onNodeWithText(prompt).performTouchInput { longClick() }
        compose.onNodeWithText("Copy prompt").performClick()
        compose.onNodeWithText("Copy prompt").assertDoesNotExist()
        val clipboard = compose.activity.getSystemService(ClipboardManager::class.java)
        assertEquals(prompt, clipboard?.primaryClip?.getItemAt(0)?.text?.toString())
    }
}
