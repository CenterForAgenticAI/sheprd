package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import kotlinx.coroutines.CompletableDeferred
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
import org.sheprd.model.AppAppearance
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.PaneKey
import org.sheprd.model.PromptRole
import org.sheprd.model.RoleBrief
import org.sheprd.model.RoleStretch
import org.sheprd.model.Roles
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.RoleByline
import org.sheprd.remote.ui.design.RoleSwitchLine
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.catalog.CatalogSamples
import org.sheprd.remote.ui.design.fill
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w390dp-h760dp-xhdpi")
class ChatRoleTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val auditor = CatalogSamples.auditor

    @Test fun theBadgeOpensTheSheetAndNothingElse() {
        var picks = 0
        var sessions = 0
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.DARK) {
                Surface(Modifier.fillMaxSize()) {
                    Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                        for (role in listOf(null, auditor)) {
                            ChatTitleRibbon(
                                "Rate limits for login", subtitle = "Claude · Opus 5.6 · High",
                                role = role?.let { RibbonRole(it, onPick = { picks += 1 }) },
                                onOpenSession = { sessions++ }, onToggleFavorite = {},
                            )
                        }
                        PromptTitle("Can the limiter be bypassed?", open = false, onToggle = {}, subtitle = "Claude · Opus 5.6", role = RibbonRole(auditor, null))
                        ChatPrompt("Add rate limiting to login: 5 tries a minute per IP.")
                        Text("The limiter is in, and login checks it before the password.")
                        RoleSwitchLine(PromptRole(auditor, null, switched = true))
                        ChatPrompt("Can the limiter be bypassed?")
                        RoleByline(auditor, "Claude")
                        Text("Yes, in one way: the IP comes from a header a caller can set.")
                        // The other works, and its mark never rests.
                        ChatAgentRow(CatalogSamples.roleRows().last(), 1, 1, onClick = {})
                        ComposerBar("", {}, "Message Claude", ComposerAction.DICTATE, {}, edge = auditor.fill) {
                            ComposerButton(Icons.Rounded.Add, "Attach", onClick = {})
                        }
                    }
                }
            }
        }
        compose.shoot("role-chat")
        compose.onNodeWithText("Security auditor · Claude · Opus 5.6 · High", useUnmergedTree = true).assertExists()
        // In no role the title is as it is without roles.
        compose.onAllNodes(hasTestTag("chat-role-badge")).assertCountEquals(2)
        compose.onAllNodes(hasTestTag("chat-role-badge"))[0].performClick()
        assertEquals(1, picks)
        assertEquals(0, sessions)
    }

    @Test fun theSheetPicksARoleAndShowsItsInstructions() {
        val picked = mutableListOf<RoleBrief?>()
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.LIGHT) {
                Surface(Modifier.fillMaxSize()) {
                    RoleSheetContent(RolesOffered.Listed(CatalogSamples.roles), auditor, enabled = true, onRetry = {}) { picked += it }
                }
            }
        }
        compose.shoot("role-sheet")
        compose.onNodeWithTag("role-security-auditor").assertIsSelected()
        compose.onNodeWithTag("role-planner").performClick()
        compose.onNodeWithTag("role-none").performClick()
        assertEquals(listOf("planner", null), picked.map { it?.id })
        compose.onNodeWithText("Show instructions").performScrollTo().performClick()
        compose.onNodeWithText("You are the security auditor", substring = true).assertExists()
    }

    @Test fun theSessionSheetLeadsToAFirstRole() {
        var opened = 0
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.DARK) {
                Surface(Modifier.fillMaxSize()) {
                    SessionSettingsContent(
                        Transcript(agent = "Claude", roles = Roles()), "Studio", null, canFavorite = false, isFavorite = false,
                        onToggleFavorite = {}, onCommand = {}, role = SessionRole(null) { opened++ },
                    )
                }
            }
        }
        compose.shoot("role-session")
        compose.onNodeWithText("None", useUnmergedTree = true).assertExists()
        compose.onNodeWithTag("session-role").performScrollTo().performClick()
        assertEquals(1, opened)
    }

    @Test fun withRolesOffAChatCanOnlyKeepOrEndItsOwn() {
        compose.setContent {
            SheprdTheme {
                RoleSheetContent(RolesOffered.Listed(CatalogSamples.roles), auditor, enabled = false, onRetry = {}) {}
            }
        }
        compose.onNodeWithTag("role-none").assertExists()
        compose.onNodeWithTag("role-security-auditor").assertIsSelected()
        compose.onNodeWithTag("role-planner").assertDoesNotExist()
    }

    @Test fun aPickShowsAtOnceAndARefusedOneGoes() {
        val answer = CompletableDeferred<String?>()
        var transcript by mutableStateOf(Transcript(agent = "Claude", roles = Roles()))
        var enabled by mutableStateOf(false)
        lateinit var state: ChatRole
        compose.setContent { state = rememberChatRole(PaneKey("d", "p"), transcript, enabled) { answer.await() } }
        compose.waitForIdle()
        assertFalse("off, and in no role", state.offered)
        assertNull(state.ribbon(canPick = true) {})
        enabled = true
        compose.waitForIdle()
        assertTrue("to pick from the session sheet", state.offered)
        assertNull("no badge in no role", state.ribbon(canPick = true) {})
        compose.runOnIdle { state.pick(CatalogSamples.roles[2]) }
        compose.runOnIdle { assertEquals(auditor, state.role) }
        answer.complete("refused")
        compose.waitForIdle()
        assertNull(state.role)

        transcript = transcript.copy(roles = Roles(listOf(RoleStretch(null, auditor))))
        enabled = false
        compose.waitForIdle()
        assertEquals("one it is in shows even when off", auditor, state.ribbon(canPick = true) {}?.role)
    }

    @Test fun onlyAnsweredPromptsNameWhoAnswers() {
        val roles = Roles(listOf(RoleStretch(2, auditor)))
        val entries = listOf(
            Entry(1, EntryKind.User("one")), Entry(2, EntryKind.Agent("done")),
            Entry(3, EntryKind.User("two")), Entry(4, EntryKind.Agent("done")),
            Entry(5, EntryKind.User("three")),
        )
        val prompts = flattenChatTurns(entries, promptsOnly = false, roles = roles).filterIsInstance<ChatListItem.Prompt>()
        assertEquals(listOf(null, auditor, auditor), prompts.map { it.role?.role })
        assertEquals(listOf(false, true, false), prompts.map { it.role?.switched })
        assertEquals(listOf(true, true, false), prompts.map { it.answered })
    }
}
