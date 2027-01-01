package org.sheprd.remote.ui.design

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.AppTextSize
import org.sheprd.model.ChatItem
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.model.HomeRow
import org.sheprd.model.TerminalItem
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.home.AgentTerminalCard
import org.sheprd.remote.ui.home.ChatListCard
import org.sheprd.remote.ui.home.groupRowShape
import org.sheprd.remote.ui.home.homeEntries
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w320dp-h380dp-xhdpi")
class AgentFooterTest {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val workspace = Home.Workspace(
        id = "w1", cwd = "/demo", label = "Android sign-in and nearby device discovery",
        pullRequest = Home.PullRequest(841, "https://example.com/pull/841", Home.PullRequest.Tone.READY),
    )
    private val chat = ChatItem(
        DemoData.studio.copy(name = "studio"), workspace,
        Home.ChatRow(
            pane = "p1", tab = "t1", title = "Check sign-in on Android", unread = true,
            summary = Home.Summary(standing = Home.Standing.IDLE, lastText = "All three devices passed `sign_in_test`."),
        ),
    )

    private fun bounds(text: String) = compose.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot

    @Test
    fun workspaceWrapsBesideTheBadgeAboveHostAndStatus() {
        val terminal = TerminalItem(
            DemoData.laptop.copy(name = "laptop"), workspace.copy(label = "Release checks", pullRequest = null),
            Home.TerminalRow(
                tab = "t2", label = "Run the test suite",
                agent = Home.TerminalRow.DetectedAgent(status = Home.AgentStatus.WORKING, preview = "Running integration tests"),
            ),
        )
        val generated = chat.copy(
            computer = chat.computer.copy(name = "desktop"),
            workspace = workspace.copy(label = "worktree-pale-arch-4153", pullRequest = null),
            chat = chat.chat.copy(
                pane = "p3", title = "Review the release notes", unread = false,
                summary = Home.Summary(standing = Home.Standing.IDLE, lastText = "The release notes are ready."),
            ),
        )
        val rows = listOf(HomeRow.Chat(chat), HomeRow.AgentTerminal(terminal), HomeRow.Chat(generated))
        val entries = homeEntries(rows)
        val appearance = mutableStateOf(AppAppearance.LIGHT)
        compose.setContent {
            SheprdTheme(appearance = appearance.value) {
                Surface(Modifier.fillMaxSize()) {
                    Column(Modifier.padding(Tokens.Space.xl)) {
                        rows.forEachIndexed { index, row ->
                            val position = groupRowShape(entries, index)
                            when (row) {
                                is HomeRow.Chat -> ChatListCard(
                                    row.item, offline = false, showsWorkspace = true,
                                    position = position, titleLines = 1, detailLines = 2, onClick = {},
                                    onToggleFavorite = {}, onToggleRead = {}, onSummarize = {},
                                    onOpenWorkspace = {}, onRestart = { null }, onAskClose = {},
                                )
                                is HomeRow.AgentTerminal -> AgentTerminalCard(
                                    row.item, offline = false, showsWorkspace = true,
                                    position = position, titleLines = 1, detailLines = 2, onClick = {},
                                )
                            }
                        }
                    }
                }
            }
        }
        for (theme in listOf(AppAppearance.LIGHT, AppAppearance.DARK)) {
            appearance.value = theme
            val preview = compose.onNodeWithText("All three devices passed sign_in_test.", useUnmergedTree = true)
                .fetchSemanticsNode().config[SemanticsProperties.Text].single()
            val code = preview.spanStyles.single { it.item.fontFamily == FontFamily.Monospace }
            assertEquals("sign_in_test", preview.text.substring(code.start, code.end))
            assertEquals(0.5f, code.item.background.alpha, 0.01f)
            compose.shoot(if (theme == AppAppearance.LIGHT) "android-agent-rows" else "android-agent-rows-dark")
        }
        val name = bounds(workspace.label)
        val badge = bounds("#841")
        val host = bounds("studio")
        val status = bounds("Finished")
        assertTrue(name.height > host.height)
        assertTrue(name.right < badge.left)
        assertEquals(name.center.y, badge.center.y, 1f)
        assertTrue(name.bottom < host.top)
        assertEquals(host.center.y, status.center.y, 1f)
        assertTrue(host.right < status.left)
        assertTrue(bounds("Release checks").bottom < bounds("laptop").top)
        assertEquals(bounds("laptop").center.y, bounds("Working").center.y, 1f)
        compose.onNodeWithText(generated.workspace.label, useUnmergedTree = true).assertDoesNotExist()
        val desktop = bounds("desktop")
        assertEquals(desktop.center.y, bounds("Idle").center.y, 1f)
        assertTrue(desktop.top - bounds("The release notes are ready.").bottom < desktop.height)
    }

    @Test
    fun groupedOfflineRowKeepsTheHostAndAnnouncesThePullRequestState() {
        val position = groupRowShape(homeEntries(listOf(HomeRow.Chat(chat))), 0)
        compose.setContent {
            SheprdTheme {
                ChatListCard(
                    chat, offline = true, showsWorkspace = false, position = position,
                    titleLines = 1, detailLines = 1, onClick = {}, onToggleFavorite = {},
                    onToggleRead = {}, onSummarize = {}, onOpenWorkspace = {},
                    onRestart = { null }, onAskClose = {},
                )
            }
        }
        compose.onNodeWithText(workspace.label, useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithText("studio", useUnmergedTree = true).assertIsDisplayed()
        val row = compose.onNodeWithText(chat.chat.title).fetchSemanticsNode().config
        val descriptions = row[SemanticsProperties.ContentDescription]
        assertTrue("Unread" in descriptions)
        assertTrue("Offline" in descriptions)
        assertEquals(1, descriptions.count { it == "Pull request 841, ready to merge" })
        assertTrue(row[SemanticsProperties.Text].none { it.text == "#841" })
    }

    @Test
    fun workspaceDetailCanStillOmitBothNamesAndTheBadge() {
        compose.setContent {
            SheprdTheme {
                ChatAgentRow(
                    chat, 1, 2, showsWorkspace = false, showsComputer = false,
                    showsPullRequest = false, onClick = {},
                )
            }
        }
        for (hidden in listOf(workspace.label, "studio", "#841")) {
            compose.onNodeWithText(hidden, useUnmergedTree = true).assertDoesNotExist()
        }
        compose.onNodeWithText("Finished", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun narrowColumnKeepsTheHostAndMovesStatusBelowIt() {
        val host = "build-machine-west"
        val item = chat.copy(computer = chat.computer.copy(name = host))
        compose.setContent {
            SheprdTheme {
                ChatAgentRow(
                    item, 1, 2, showsWorkspace = false, showsPullRequest = false, offline = true,
                    onClick = {}, modifier = Modifier.width(200.dp),
                )
            }
        }
        compose.onNodeWithText(workspace.label, useUnmergedTree = true).assertDoesNotExist()
        assertTrue(bounds(host).bottom < bounds("Finished").top)
    }

    @Test
    fun runningClockKeepsTheSameFooterHeightAcrossDigitsAndMinutes() {
        compose.mainClock.autoAdvance = false
        val seconds = mutableLongStateOf(4L)
        compose.setContent {
            val summary = Home.Summary(
                standing = Home.Standing.WORKING,
                turnStartedMs = System.currentTimeMillis() - seconds.longValue * 1000,
                lastText = "Testing",
            )
            SheprdTheme {
                ChatAgentRow(
                    chat.copy(chat = chat.chat.copy(summary = summary)), 1, 1,
                    showsWorkspace = false, showsPullRequest = false, onClick = {},
                    modifier = Modifier.width(192.dp),
                )
            }
        }
        fun rowHeight() = compose.onNodeWithText("studio").fetchSemanticsNode().boundsInRoot.height
        val height = rowHeight()
        val labels = mutableSetOf<String>()
        for (elapsed in listOf(4L, 54L, 64L, 594L, 604L, 654L)) {
            seconds.longValue = elapsed
            compose.mainClock.advanceTimeByFrame()
            val clock = compose.onNodeWithText("Working · ", substring = true, useUnmergedTree = true)
                .fetchSemanticsNode()
            assertTrue(labels.add(clock.config[SemanticsProperties.Text].single().text))
            assertTrue("Clock should already be stacked at ${elapsed}s", bounds("studio").bottom < clock.boundsInRoot.top)
            assertEquals(height, rowHeight(), 0f)
        }
    }

    @Test
    fun doubleSystemFontScaleReservesFourScaledCaptionWidths() {
        val item = chat.copy(workspace = workspace.copy(label = "Release notes"))
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale = 2f)) {
                SheprdTheme {
                    ChatAgentRow(item, 1, 1, onClick = {}, modifier = Modifier.width(220.dp))
                }
            }
        }
        assertTrue(bounds("Release notes").bottom < bounds("#841").top)
        assertTrue(bounds("#841").bottom < bounds("studio").top)
    }

    @Test
    fun largeTextMovesTheBadgeBelowTheTitleWhenTooLittleRoomRemains() {
        val item = chat.copy(workspace = workspace.copy(label = "Release notes"))
        compose.setContent {
            SheprdTheme(textSize = AppTextSize.EXTRA_LARGE) {
                ChatAgentRow(item, 1, 2, onClick = {}, modifier = Modifier.width(160.dp))
            }
        }
        val badge = bounds("#841")
        assertTrue(bounds("Release notes").bottom < badge.top)
        assertTrue(badge.bottom < bounds("studio").top)
    }
}
