package org.sheprd.remote.ui.chat

import android.app.Application
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.ChatCommand
import org.sheprd.model.TimeLimit
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.RunningLine
import org.sheprd.remote.ui.design.RunningWork
import org.sheprd.remote.ui.design.TimeLimitSheetContent
import org.sheprd.remote.ui.design.TimerAction
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.SheprdTheme

private const val NOW = 1_800_000_000_000L

/** The time until Sheprd stops the agent; with `-Psheprd.shots=DIR` it also leaves pictures there. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class TimeLimitTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    /** The turning mark would otherwise keep the test's clock busy for good. */
    @Before
    fun holdStill() {
        val resolver = ApplicationProvider.getApplicationContext<Application>().contentResolver
        Settings.Global.putFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
    }

    private val working = RunningWork(null, NOW - 1_081_000)
    private fun left(seconds: Long) = TimeLimit(NOW + seconds * 1000)

    private fun draw(appearance: AppAppearance = AppAppearance.DARK, content: @Composable () -> Unit) = compose.setContent {
        SheprdTheme(appearance = appearance) { Page(content) }
    }

    @Composable
    private fun Page(content: @Composable () -> Unit) = Column(
        Modifier.background(MaterialTheme.colorScheme.background).fillMaxWidth().padding(Tokens.Space.l),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
    ) { content() }

    @Test
    fun `the time left opens what changes it`() {
        val picked = mutableListOf<TimerAction>()
        draw { RunningLine(working, left(2519), onAction = { picked += it }, clock = { NOW }) }
        compose.onNodeWithText("Thinking").assertExists()
        compose.onNodeWithText("41:59", useUnmergedTree = true).assertDoesNotExist()
        for (name in listOf("Add 15 minutes", "Change time…", "Turn off")) {
            compose.onNodeWithContentDescription("Sheprd stops the agent in 41 minutes 59 seconds").performClick()
            compose.onNodeWithText(name).performClick()
        }
        assertEquals(TimerAction.entries, picked)
    }

    @Test
    fun `a chat that takes no commands only shows the time`() {
        draw { RunningLine(null, left(48), clock = { NOW }) }
        compose.onNodeWithTag("chat-time-limit").assertHasNoClickAction()
    }

    @Test
    fun `once the time is up the line says how to go on`() {
        draw { RunningLine(null, TimeLimit(NOW, reached = true), onAction = {}, clock = { NOW }) }
        compose.onNodeWithText("Time is up. Send a message to go on.").assertExists()
        compose.onNodeWithTag("chat-time-limit").assertDoesNotExist()
    }

    @Test
    fun `the sheet starts the length picked, an hour unless changed`() {
        val started = mutableListOf<Long>()
        draw { TimeLimitSheetContent(running = false, clock = { NOW }) { started += it } }
        compose.onNodeWithText("1 hour").assertIsSelected()
        compose.onNodeWithText("Start Timer").performClick()
        compose.onNodeWithText("4 hours").performClick()
        compose.onNodeWithText("4 hours").assertIsSelected()
        compose.onNodeWithText("Start Timer").performClick()
        assertEquals(listOf(3600L, 14_400L), started)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `a limit shows before the computer confirms it, and goes when refused`() = runTest(UnconfinedTestDispatcher()) {
        var answer = CompletableDeferred<String?>()
        val timer = ChatTimer(this, now = { NOW }) { answer.await() }
        timer.set(3600)
        assertEquals(left(3600), timer.limit)
        // The computer's own replaces it.
        timer.follow(left(3601))
        assertEquals(left(3601), timer.limit)
        timer.set(null)
        assertNull(timer.limit)
        answer.complete("No.")
        assertEquals(left(3601), timer.limit)
        answer = CompletableDeferred()
        timer.follow(null)
        assertNull(timer.limit)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `more time counts from the computer's end whatever this phone's clock says`() = runTest(UnconfinedTestDispatcher()) {
        val sent = mutableListOf<ChatCommand>()
        // This phone is 20 minutes ahead: by its clock the limit has passed.
        val timer = ChatTimer(this, now = { NOW + 1_200_000 }) { sent += it; null }
        timer.extend()
        timer.follow(left(600))
        timer.extend()
        assertEquals(left(1500), timer.limit)
        timer.follow(TimeLimit(NOW, reached = true))
        timer.extend()
        assertEquals(listOf<ChatCommand>(ChatCommand.ExtendTimeLimit(900)), sent)
    }

    @Test
    fun shots() {
        var appearance by mutableStateOf(AppAppearance.DARK)
        var sheet by mutableStateOf(false)
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                Page {
                    if (sheet) {
                        TimeLimitSheetContent(running = false, clock = { NOW }) {}
                    } else {
                        for ((work, limit) in listOf(
                            working to left(2519),
                            RunningWork("cargo nextest run --workspace --locked", NOW - 1_081_000) to left(48),
                            null to left(2519),
                            null to TimeLimit(NOW, reached = true),
                        )) {
                            RunningLine(work, limit, onAction = {}, clock = { NOW })
                            ComposerBar(
                                "", {}, "Message Claude", action = if (work != null) ComposerAction.STOP else ComposerAction.DICTATE, onAction = {},
                                attach = { ComposerButton(Icons.Rounded.Add, "Attach", onClick = {}) },
                            )
                        }
                    }
                }
            }
        }
        for (shown in listOf(AppAppearance.DARK, AppAppearance.LIGHT)) {
            appearance = shown
            sheet = false
            compose.shoot("time-limit-lines-${shown.name.lowercase()}")
            sheet = true
            compose.shoot("time-limit-sheet-${shown.name.lowercase()}")
        }
    }
}
