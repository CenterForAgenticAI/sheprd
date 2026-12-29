package org.sheprd.model

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentScreensTests {
    private fun json(text: String): JsonObject = Json.parseToJsonElement(text).jsonObject

    private val home = Home(
        computer = "m4max",
        fingerprint = "aa",
        connected = true,
        waiting = 0,
        workspaces = listOf(
            Home.Workspace(
                id = "w1",
                label = "sheprd",
                cwd = "/src",
                chats = listOf(Home.ChatRow(pane = "p-chat", tab = "t1", title = "Fix login")),
                terminals = listOf(
                    Home.TerminalRow(tab = "t2", label = "zsh", panes = listOf(Home.TerminalRow.Pane("p-term"))),
                    Home.TerminalRow(
                        tab = "t3",
                        label = "claude",
                        panes = listOf(Home.TerminalRow.Pane("p-agent")),
                        agent = Home.TerminalRow.DetectedAgent(pane = "p-agent", title = "Review", transcript = true),
                    ),
                ),
            ),
        ),
    )

    @Test
    fun everyScreenTheDaemonSendsReadsBackAsItWasWritten() {
        val wire = listOf(
            """{"screen":"home"}""",
            """{"screen":"workspaces"}""",
            """{"screen":"pull_requests"}""",
            """{"screen":"settings"}""",
            """{"screen":"settings_page","page":"desk-hold"}""",
            """{"screen":"new_workspace"}""",
            """{"screen":"chat","pane":"p1"}""",
            """{"screen":"term","pane":"p1"}""",
            """{"screen":"workspace","workspace":"w1"}""",
            """{"screen":"changes","workspace":"w1"}""",
            """{"screen":"computer","computer":"m4max"}""",
        )
        for (text in wire) {
            val screen = AgentScreen.parse(json(text))
            assertEquals(text, json(text), screen!!.toJson())
        }
    }

    @Test
    fun anUnknownScreenOrAnEmptyIdNamesNothing() {
        assertNull(AgentScreen.parse(json("""{"screen":"browser"}""")))
        assertNull(AgentScreen.parse(json("""{"screen":"chat","pane":""}""")))
        assertNull(AgentScreen.parse(json("""{"screen":"settings_page","page":"font"}""")))
        assertNull(AgentScreen.parse(null))
    }

    @Test
    fun highlightsAndPagesKeepTheDaemonsNames() {
        assertEquals(11, AgentHighlight.entries.size)
        assertEquals(AgentHighlight.FACE_ID, AgentHighlight.parse("face-id"))
        assertEquals(AgentSettingsPage.PRIVACY, AgentHighlight.FACE_ID.page)
        assertEquals(AgentSettingsPage.TERMINAL_KEYS, AgentSettingsPage.parse("terminal-keys"))
        assertNull(AgentHighlight.parse("nope"))
    }

    @Test
    fun aPaneResolvesToTheChatOrTerminalShowingIt() {
        assertEquals(
            AgentRoute.Chat(PaneKey("dev", "p-chat"), "Fix login"),
            AgentRoute.of(AgentScreen.Chat("p-chat"), "dev", home),
        )
        // A terminal agent shown as a chat opens as one.
        assertEquals(
            AgentRoute.Chat(PaneKey("dev", "p-agent"), "Review"),
            AgentRoute.of(AgentScreen.Chat("p-agent"), "dev", home),
        )
        // A chat that is a plain terminal opens in its terminal.
        assertEquals(
            AgentRoute.Term(PaneKey("dev", "p-term"), "zsh"),
            AgentRoute.of(AgentScreen.Chat("p-term"), "dev", home),
        )
        assertEquals(
            AgentRoute.Changes(WorkspaceKey("dev", "w1")),
            AgentRoute.of(AgentScreen.Changes("w1"), "dev", home),
        )
        assertNull(AgentRoute.of(AgentScreen.Workspace("w9"), "dev", home))
        assertNull(AgentRoute.of(AgentScreen.Chat("p-chat"), "dev", null))
        assertNull(AgentRoute.of(AgentScreen.Home, "dev", home))
    }

    @Test
    fun desktopTmuxLinksRouteToTheListedPhonePane() {
        val address = "tmux-0123abcd-0123-4567-89ab-0123456789ab"
        val listed = "tmux:$address"
        val workspace = home.workspaces.single().copy(
            chats = listOf(Home.ChatRow(pane = listed, tab = "t1", title = "Build")),
            terminals = listOf(Home.TerminalRow(tab = "t1", label = "zsh", panes = listOf(Home.TerminalRow.Pane(listed)))),
        )
        val machine = home.copy(workspaces = listOf(workspace))
        val key = PaneKey("dev", listed)
        fun route(kind: String) = AgentRoute.of(ScreenLink.parse("sheprd://$kind/core:$address")!!.screen, "dev", machine)
        assertEquals(AgentRoute.Chat(key, "Build"), route("chat"))
        assertEquals(AgentRoute.Term(key, "zsh"), route("term"))
        assertFalse(AgentRoute.paneNamed(listed, address))
        assertFalse(AgentRoute.paneNamed("tmux:tmux-invalid", "core:tmux-invalid"))
        assertFalse(AgentRoute.paneNamed(listed, "core:${address.dropLast(1)}c"))
    }

    @Test
    fun aCorePaneIsNamedByItsDesktopAddress() {
        // "ab" is 0x61 0x62.
        assertTrue(AgentRoute.paneNamed("core:0123abcd-6162", "core:ab"))
        assertTrue(AgentRoute.paneNamed("core:0123abcd-74313364", "t13d"))
        assertFalse(AgentRoute.paneNamed("core:0123abcd-74313364", "t13D"))
        assertFalse(AgentRoute.paneNamed("core:0123abcd-7031", "p1"))
        assertFalse(AgentRoute.paneNamed("core:0123abcd-6162", "core:ac"))
        assertFalse(AgentRoute.paneNamed("core:0123abc-6162", "core:ab"))
        assertFalse(AgentRoute.paneNamed("core:0123abcd-6162", "core:a-b"))
        assertTrue(AgentRoute.paneNamed("p1", "p1"))
    }

    @Test
    fun aGuideReadsItsWordsHighlightAndAskingAgent() {
        val drive = LiveHome().event(
            """{"type":"drive","id":7,"command":"guide","text":"Turn this on","highlight":"haptics","from":{"screen":"chat","pane":"p1"}}""",
        ) as LiveEvent.Drive
        assertEquals("Turn this on", drive.text)
        assertEquals(AgentHighlight.HAPTICS, AgentHighlight.parse(drive.highlight))
        assertEquals(AgentScreen.Chat("p1"), AgentScreen.parse(drive.from))
        val plain = LiveHome().event("""{"type":"drive","id":8,"command":"guide","text":"Look","highlight":null}""") as LiveEvent.Drive
        assertNull(plain.highlight)
    }
}
