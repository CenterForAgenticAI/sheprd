package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.FirstPrompt
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.theme.SheprdTheme

/** A long chat's title is the prompt it started from, and its panel has that one whole. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class FirstPromptTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val first = FirstPrompt(
        1,
        "Simple should let plugins replace its navigation. I want to pick which one I use, or ask in a chat " +
            "for a new one.\nKeep the current sidebar as the default.",
    )
    private val latest = FirstPrompt(90, "Fix all review issues, commit, push, and loop until it passes.")

    @Test fun theRibbonOpensBothPrompts() {
        val ribbon = ChatTitle.ribbon("Fix all review issues, commit…", first, latest)!!
        var open by mutableStateOf(false)
        var appearance by mutableStateOf(AppAppearance.LIGHT)
        val went = mutableListOf<String>()
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                Surface(Modifier.fillMaxSize()) {
                    Column {
                        ChatTopBar(
                            title = ribbon.title, promptOpen = open, onTogglePrompt = { open = !open },
                            answering = false, running = 0,
                            workspace = Home.Workspace("w1", "layout plugins", cwd = "/project"),
                            onOpenWorkspace = {}, onBack = {}, subtitle = "First prompt · Claude · Opus 5.6",
                        ) {}
                        if (open) {
                            PromptPanel(
                                prompt = ribbon.latest.text, session = "Claude · Opus 5.6", favorite = false,
                                onReveal = { went += "latest" }, onSession = {}, onFavorite = {},
                                first = ribbon.first?.text, onRevealFirst = { went += "first" },
                            )
                        } else {
                            PinnedPromptCard(latest.text, onReveal = {})
                        }
                    }
                }
            }
        }
        compose.onNodeWithText("First prompt · Claude · Opus 5.6").assertIsDisplayed()
        compose.shoot("chat-first-prompt")
        compose.onNodeWithTag("chat-prompt-title").performClick()
        compose.onNodeWithText(first.text).assertIsDisplayed()
        compose.onNodeWithText(latest.text).assertIsDisplayed()
        compose.shoot("chat-first-prompt-panel")
        appearance = AppAppearance.DARK
        compose.shoot("chat-first-prompt-panel-dark")
        compose.onNodeWithText("Go to first prompt").performClick()
        compose.onNodeWithText("Go to latest prompt").performClick()
        assertEquals(listOf("first", "latest"), went)
    }

    @Test fun aLongChatAsksOnceAndAShortOneNever() {
        val whole = Transcript(agent = "Claude", entries = listOf(Entry(1, EntryKind.User("Start")), Entry(2, EntryKind.Agent("Done."))))
        val cut = Transcript(agent = "Claude", truncated = true, entries = listOf(Entry(80, EntryKind.User("Later"))))
        var live by mutableStateOf(whole)
        var epoch by mutableStateOf("one")
        var fails = false
        val asked = mutableListOf<String>()
        var shown: FirstPrompt? = null
        compose.setContent {
            shown = rememberFirstPrompt(PaneKey("device", "chat"), epoch, live, enabled = true) {
                asked += it
                if (fails) throw IOException("offline")
                first
            }
        }
        compose.waitForIdle()
        assertEquals(FirstPrompt(1, "Start"), shown)
        // The window moves past a prompt already seen.
        live = cut
        compose.waitForIdle()
        assertEquals(FirstPrompt(1, "Start"), shown)
        assertEquals(emptyList<String>(), asked)
        // Another conversation in the pane.
        epoch = "two"
        compose.waitForIdle()
        assertEquals(first, shown)
        fails = true
        epoch = "three"
        compose.waitForIdle()
        assertNull(shown)
        assertEquals(listOf("two", "three"), asked)
    }
}
