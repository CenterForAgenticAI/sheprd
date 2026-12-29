package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import org.sheprd.model.AppAppearance
import org.sheprd.model.ComposerChoice
import org.sheprd.model.ComposerChoice.Tab
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.TextShortcuts
import org.sheprd.model.Transcript
import org.sheprd.model.TranscriptStatus
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.ComposerPalette
import org.sheprd.remote.ui.theme.SheprdTheme

/** The + sheet's Suggestions, on a narrow phone. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class ComposerPaletteTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val chat = Transcript(
        agent = "Claude", status = TranscriptStatus.Idle, runsCommands = true,
        entries = listOf(
            Entry(1, EntryKind.Agent("::next Commit and open a PR")),
            Entry(2, EntryKind.User("Commit and open a PR")),
            Entry(3, EntryKind.Agent("::next Merge PR #12 `$ gh pr merge 12 --merge`\n::next Apply the fix to iOS too")),
        ),
    )
    private var tab by mutableStateOf(Tab.Suggestions)
    private val picked = mutableListOf<ComposerChoice>()

    private fun draw(suggests: Boolean) = compose.setContent {
        SheprdTheme(appearance = AppAppearance.DARK) {
            ComposerPalette(
                "Claude", ComposerChoice.suggestions(chat, null, TextShortcuts(emptyList())), tab,
                busy = false, full = false, onTab = { tab = it }, onDismiss = {}, onPick = { picked += it },
                onPhotos = {}, onCamera = {}, onPaste = null, onContext = {}, onManage = {}, suggests = suggests,
                sendsImmediately = { it.sendsImmediately("", hasAttachments = false, canSend = true, offered = listOfNotNull(it.suggestion)) },
            )
        }
    }

    @Test
    fun aChatBringsBackCurrentAndEarlierSuggestions() {
        draw(suggests = true)
        compose.onNodeWithText("Suggested now").assertIsDisplayed()
        compose.onNodeWithText("Earlier in this chat").assertExists()
        compose.onNodeWithContentDescription("Run immediately", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription("Send immediately", useUnmergedTree = true).assertExists()
        compose.shoot("composer-suggestions", ShadowDialog.getLatestDialog().window)
        compose.onNodeWithText("Apply the fix to iOS too").performClick()
        assertEquals(listOf("Apply the fix to iOS too"), picked.map { it.insertion })
    }

    @Test
    fun aFirstPromptHasNoSuggestionsEvenWhenTheTabWasRemembered() {
        draw(suggests = false)
        compose.onAllNodesWithText("Suggestions").assertCountEquals(0)
        compose.onNodeWithText("Search commands").assertExists()
    }
}
