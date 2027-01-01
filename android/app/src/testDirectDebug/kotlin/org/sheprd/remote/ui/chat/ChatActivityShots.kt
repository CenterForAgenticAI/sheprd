package org.sheprd.remote.ui.chat

import android.app.Application
import android.provider.Settings
import androidx.activity.ComponentDialog
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import org.sheprd.model.AgentActivity
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.AppAppearance
import org.sheprd.model.ChatRail
import org.sheprd.model.Home
import org.sheprd.model.PlanEntry
import org.sheprd.model.PlanStatus
import org.sheprd.model.RailPicks
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.catalog.RailSamples
import org.sheprd.remote.ui.theme.SheprdTheme

/** Walks the activity sheet's pages; with `-Psheprd.shots=DIR` it leaves pictures of them. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h1700dp-xhdpi")
class ChatActivityShots {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private var page by mutableStateOf<ActivityPage?>(null)
    private var rail by mutableStateOf(RailSamples.rail)
    private var picks by mutableStateOf(emptyMap<String, RailPicks>())
    private var stopFailure: String? = null
    private val did = mutableListOf<String>()

    private val transcript = Transcript(
        agent = "Claude",
        activities = listOf(AgentActivity(callId = "s", kind = AgentActivityKind.SHELL, label = "cargo test", stoppable = true, startedMs = System.currentTimeMillis())),
        plan = listOf(PlanEntry(content = "Read the protocol", status = PlanStatus.COMPLETED), PlanEntry(content = "Draw panels", status = PlanStatus.PENDING)),
    )

    private fun show(appearance: AppAppearance = AppAppearance.LIGHT, takesPrompts: Boolean = true) = compose.setContent {
        SheprdTheme(appearance = appearance) {
            CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                AgentActivityContent(
                    transcript,
                    knownPulls = emptyList(),
                    actions = RailActions(
                        openPullRequest = { did += "pull ${it.number}" },
                        copy = { did += "copy $it" },
                        draft = { text: String -> did += "draft $text"; Unit }.takeIf { takesPrompts },
                        send = { text: String -> did += "send $text"; Unit }.takeIf { takesPrompts },
                    ),
                    onStopActivity = { stopFailure },
                    modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceContainerLow),
                    rail = rail,
                    branch = Home.PullRequest(7, "https://github.com/acme/forecast/pull/7", Home.PullRequest.Tone.ATTENTION),
                    page = page,
                    onPage = { page = it },
                    picks = picks,
                    onPick = { panel, change -> picks = picks + (panel to change(picks[panel] ?: RailPicks())) },
                )
            }
        }
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi")
    fun steerableChatsOpenFromActivity() {
        // The working indicators otherwise keep Compose waiting for an idle frame.
        Settings.Global.putFloat(compose.activity.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        val workers = listOf(
            "Authentication and discovery", "Streaming runner", "Provider transports",
            "Desktop settings", "Provider management", "Built-in harness", "Model contracts",
        ).mapIndexed { index, title ->
            val status = when (index) {
                0 -> Home.AgentStatus.BLOCKED
                6 -> Home.AgentStatus.DONE
                else -> Home.AgentStatus.WORKING
            }
            Home.ChatRow(pane = "worker-$index", tab = "t$index", title = title, status = status)
        }
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.LIGHT) {
                AgentActivityContent(
                    transcript, knownPulls = emptyList(), workers = workers,
                    actions = RailActions(openPullRequest = {}, openWorker = { did += it.pane }),
                    onStopActivity = { null },
                    modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceContainerLow),
                    page = page, onPage = { page = it },
                )
            }
        }
        compose.shoot("android-activity")
        compose.onNodeWithText("5 running").assertExists()
        compose.onNodeWithText("Sub-agents").performClick()
        compose.shoot("android-workers")
        compose.onNodeWithText("Provider transports").performClick()
        assertEquals(listOf("worker-2"), did)
    }

    @Test
    fun whatNeedsThePersonLeadsAndEachLineOpensItsPage() {
        show()
        compose.shoot("activity-overview-light")
        compose.onNodeWithText("3 things to fix").assertExists()
        compose.onNodeWithText("1 of 2").assertExists()
        compose.onNodeWithText("Pull request #7").performClick()
        assertEquals(listOf("pull 7"), did)

        compose.onNodeWithText("Plan").performClick()
        compose.onNodeWithText("Draw panels").assertExists()
        compose.onNodeWithText("3 things to fix").assertDoesNotExist()
        compose.onNodeWithContentDescription("Back to Activity").performClick()

        compose.onNodeWithText("restores_tabs").performClick()
        assertEquals(ActivityPage.Panel("chat-run-tests"), page)
        compose.waitForIdle()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertNull(page)
        compose.onNodeWithText("3 things to fix").assertExists()
    }

    @Test
    fun aPanelSendsOnlyOnceConfirmedAndHidesWhatItCannotCheck() {
        page = ActivityPage.Panel("chat-run-tests")
        show()
        compose.shoot("activity-panel-light")
        compose.onNodeWithText("Merge when ready").assertDoesNotExist()
        compose.onNodeWithText("restores_tabs").performClick()
        assertEquals(listOf("draft Fix restores_tabs"), did)

        compose.onNodeWithText("Fix the tests").performClick()
        assertEquals(1, did.size)
        val prompt = "Fix restores_tabs and keeps_order, then run the suite again."
        compose.onNodeWithText(prompt).assertExists()
        compose.onNodeWithText("Cancel").performClick()
        assertEquals(1, did.size)
        compose.onNodeWithText("Fix the tests").performClick()
        compose.onNodeWithText("Send").performClick()
        assertEquals("send $prompt", did.last())
    }

    @Test
    fun whatThePersonSetsOutlivesThePage() {
        page = ActivityPage.Panel("chat-run-tests")
        show()
        val box = hasText("Checked on a phone") and isToggleable()
        compose.onNode(box).performScrollTo().assertIsOff().performClick().assertIsOn()
        compose.onNode(hasText("Failed") and isSelectable()).performScrollTo().performClick().assertIsSelected()
        page = null
        compose.waitForIdle()
        page = ActivityPage.Panel("chat-run-tests")
        compose.onNode(box).performScrollTo().assertIsOn()
        compose.onNode(hasText("Failed") and isSelectable()).performScrollTo().assertIsSelected()
    }

    @Test
    fun aStopThatFailsSaysSoOnItsOwnPageOnly() {
        stopFailure = "The computer is offline."
        page = ActivityPage.Of(ActivitySection.SHELLS)
        // A running shell spins for good, so the clock moves by hand.
        compose.mainClock.autoAdvance = false
        show()
        compose.onNodeWithContentDescription("Stop cargo test").performClick()
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("The computer is offline.").assertExists()
        page = ActivityPage.Panel("chat-run-tests")
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Fix the tests").assertExists()
        compose.onNodeWithText("The computer is offline.").assertDoesNotExist()
    }

    @Test
    fun aPanelTheAgentRemovesGivesWayToTheOverview() {
        page = ActivityPage.Panel("chat-size")
        show(AppAppearance.DARK, takesPrompts = false)
        rail = ChatRail()
        compose.waitForIdle()
        assertNull(page)
        compose.onNodeWithText("1 thing to fix").assertExists()
        rail = RailSamples.rail
        compose.shoot("activity-overview-dark")
        page = ActivityPage.Panel("chat-run-tests")
        compose.shoot("activity-panel-dark")
        compose.onNodeWithText("Fix the tests").assertDoesNotExist()
        compose.onNodeWithText("Copy command").assertExists()
    }

    @Test
    fun backLeavesAPageThenTheSheet() {
        var open by mutableStateOf(true)
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.LIGHT) {
                if (open) {
                    AgentActivitySheet(
                        transcript, rail,
                        branch = null, knownPulls = emptyList(),
                        actions = RailActions(openPullRequest = {}),
                        onDismiss = { open = false }, onWatch = {}, onStopActivity = { null },
                    )
                }
            }
        }
        // The sheet is a window of its own, which gets the Back.
        fun back() {
            compose.waitForIdle()
            compose.runOnUiThread { (ShadowDialog.getLatestDialog() as ComponentDialog).onBackPressedDispatcher.onBackPressed() }
            compose.waitForIdle()
        }
        compose.onNodeWithText("Plan").performClick()
        compose.onNodeWithText("Draw panels").assertExists()
        back()
        assertTrue(open)
        compose.onNodeWithText("2 things to fix").assertExists()
        back()
        assertFalse(open)
    }
}
