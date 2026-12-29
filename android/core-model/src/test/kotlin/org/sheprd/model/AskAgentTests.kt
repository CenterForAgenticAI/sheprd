package org.sheprd.model

import kotlinx.serialization.encodeToString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AskAgentTests {
    private fun computer(device: String, digit: Char) = Computer(device, device, emptyList(), Fingerprint("$digit".repeat(64)))
    private val mac = computer("Mac", 'a')
    private val linux = computer("Linux", 'b')

    private fun home(vararg workspaces: Home.Workspace) =
        Home(computer = "x", fingerprint = "x", connected = true, waiting = 0, workspaces = workspaces.toList())

    private fun chat(pane: String, title: String, status: Home.AgentStatus, endedMs: Long = 0) =
        Home.ChatRow(pane = pane, tab = "t", title = title, status = status, summary = Home.Summary(lastTurnEndedMs = endedMs))

    private val pull = Home.PullRequest(2206, "https://github.com/o/r/pull/2206", Home.PullRequest.Tone.READY)
    private val relay = Home.Workspace(
        id = "w1",
        label = "relay",
        branch = "fix/relay",
        cwd = "/r",
        pullRequest = pull,
        chats = listOf(
            chat("p1", "Fix\nthe  relay", Home.AgentStatus.IDLE, endedMs = 5),
            chat("p2", "Newer", Home.AgentStatus.WORKING, endedMs = 9),
        ),
    )
    private val shells = Home.Workspace(
        id = "w2",
        label = "api",
        cwd = "/a",
        terminals = listOf(
            Home.TerminalRow(
                tab = "t2",
                label = "claude",
                panes = listOf(Home.TerminalRow.Pane("core:0123abcd-7437")),
                agent = Home.TerminalRow.DetectedAgent(
                    pane = "core:0123abcd-7437", title = "Review", status = Home.AgentStatus.BLOCKED,
                ),
            ),
        ),
    )
    private val bare = Home.Workspace(
        id = "w/3",
        label = "notes",
        cwd = "/n",
        terminals = listOf(Home.TerminalRow(tab = "t3", label = "zsh", panes = listOf(Home.TerminalRow.Pane("p9")))),
    )

    @Test
    fun everyComputersPlacesAreListedTheOnesThatNeedYouFirst() {
        val places = AskAgent.places(
            listOf(mac to home(relay), linux to home(shells, bare), computer("Off", 'c') to null),
            mapOf(pull.url to "Keep the relay up"),
        )
        assertEquals(
            """
            - Review · space api · Linux · needs you · sheprd://term/core:0123abcd-7437?on=bbbbbbbbbbbbbbbb
            - Newer · space relay · branch fix/relay · PR #2206 Keep the relay up · Mac · working · sheprd://chat/p2?on=aaaaaaaaaaaaaaaa
            - Fix the relay · space relay · branch fix/relay · PR #2206 Keep the relay up · Mac · idle · sheprd://chat/p1?on=aaaaaaaaaaaaaaaa
            - space notes · Linux · sheprd://workspace/w%2F3?on=bbbbbbbbbbbbbbbb

            """.trimIndent(),
            places,
        )
    }

    @Test
    fun placesAreCutAtALineAndFieldsAtTheirLimit() {
        val many = home(relay.copy(chats = (1..500).map { chat("p$it", "é".repeat(300), Home.AgentStatus.IDLE) }))
        val byLines = AskAgent.places(listOf(mac to many), maxBytes = Int.MAX_VALUE)
        assertEquals(AskAgent.MAX_LINES, byLines.lines().count { it.isNotEmpty() })
        assertTrue(byLines.startsWith("- ${"é".repeat(119)}… · space relay · "))
        val byBytes = AskAgent.places(listOf(mac to many))
        assertTrue(byBytes.toByteArray().size <= AskAgent.MAX_BYTES)
        assertTrue(byBytes.endsWith("?on=aaaaaaaaaaaaaaaa\n"))
        assertTrue(byLines.startsWith(byBytes))
    }

    @Test
    fun aFinderIsAWorkspaceOfItsOwnInTheHomeFolder() {
        val request = AskAgent.request(" relay\nfix ", "/Users/me", "codex", "- a\n")
        assertEquals("Find: relay fix", request.title)
        assertEquals("Find “relay fix”. I searched Sheprd and nothing matched.", request.prompt)
        assertEquals(
            """{"cwd":"/Users/me","agent":"codex","prompt":"Find “relay fix”. I searched Sheprd and nothing matched.",""" +
                """"title":"Find: relay fix","separate":true,"find":{"places":"- a\n"}}""",
            SheprdJson.encodeToString(request),
        )
        assertEquals("Find: ${"👍".repeat(39)}…", AskAgent.request("👍".repeat(41), "/", "codex", "").title)
        // Every other request says nothing of it.
        val plain = SheprdJson.encodeToString(NewWorkspaceRequest(cwd = "/a", agent = "codex"))
        assertFalse("find" in plain || "separate" in plain)
    }

    @Test
    fun aSearchMatchesABranchAndItsPullRequestsNumber() {
        val chat = ChatItem(mac, relay, relay.chats.last())
        for (query in listOf("", "newer", "2206", "#2206", "#22", "FIX/relay", "mac")) assertTrue(query, chat.matchesSearch(query))
        for (query in listOf("206", "#", "#2207", "nope")) assertFalse(query, chat.matchesSearch(query))
        val agent = TerminalItem(linux, shells.copy(pullRequest = pull), shells.terminals.single())
        assertTrue(agent.matchesSearch("#2206"))
        assertFalse(TerminalItem(linux, shells, shells.terminals.single()).matchesSearch("2206"))
    }

    /** A chat's row can show a pull request other than its workspace's. */
    @Test
    fun aSearchMatchesAPullRequestItsUpdateNames() {
        fun chat(update: UpdateDigest) =
            ChatItem(mac, relay, relay.chats.last().copy(summary = Home.Summary(update = update)))
        val failed = chat(UpdateDigest("pull_requests", "failed", "#2837, #2841 · 2 of 15 checks failed"))
        for (query in listOf("2837", "#2837", "#284")) assertTrue(query, failed.matchesSearch(query))
        for (query in listOf("15", "837", "#")) assertFalse(query, failed.matchesSearch(query))
        assertFalse(chat(UpdateDigest("cpu", "note", "#2837")).matchesSearch("2837"))
    }

    @Test
    fun aNewWorkspaceStartsWithTheLastWorkspacesAgent() {
        val options = NewOptions(agents = listOf(AgentChoice("claude", "Claude"), AgentChoice("codex", "Codex")))
        val made = RecentWorkspace.Made("mac", RecentWorkspace("/a", agent = "codex"))
        assertEquals("codex", options.startingAgent(null, made, "claude")?.id)
        assertEquals("claude", options.startingAgent("claude", made, "codex")?.id)
        assertEquals("codex", options.startingAgent("", null, "codex")?.id)
    }
}
