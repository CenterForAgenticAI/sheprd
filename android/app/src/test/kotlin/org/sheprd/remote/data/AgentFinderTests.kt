package org.sheprd.remote.data

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.AgentChoice
import org.sheprd.model.AskAgent
import org.sheprd.model.Computer
import org.sheprd.model.Created
import org.sheprd.model.DemoData
import org.sheprd.model.Fingerprint
import org.sheprd.model.NewOptions
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.RecentWorkspace

@OptIn(ExperimentalCoroutinesApi::class)
class AgentFinderTests {
    private val offered = NewOptions(agents = listOf(AgentChoice("codex", "Codex")), home = "/Users/me")
    private val sent = mutableListOf<NewWorkspaceRequest>()
    private val waitedFor = mutableListOf<NewWorkspaceRequest>()

    private fun TestScope.finder(
        options: suspend () -> Result<NewOptions> = { Result.success(offered) },
        started: Result<Boolean> = Result.success(true),
    ) = AgentFinder(
        scope = backgroundScope,
        options = { options() },
        agent = { it.agents.first().id },
        start = { _, request, _ -> sent += request; started },
        create = { _, request, _ -> waitedFor += request; Result.success(Unit) },
    )

    private fun AgentFinder.status(query: String) = AgentFinder.status(query, attempt.value, emptyList())

    @Test
    fun `a tap shows at once and is not sent twice`() = runTest {
        val answer = CompletableDeferred<Result<NewOptions>>()
        val finder = finder(options = { answer.await() })
        finder.ask(" relay ", "mac", "HOME") { "- a\n" }
        assertTrue(finder.status("relay").starting)
        finder.ask("relay", "mac", "HOME") { "- a\n" }
        answer.complete(Result.success(offered))
        runCurrent()
        assertEquals(listOf(AskAgent.request("relay", "/Users/me", "codex", "- a\n")), sent)
        assertNull(finder.attempt.value)
    }

    @Test
    fun `a failure shows beside its own search and can be tried again`() = runTest {
        val finder = finder(started = Result.failure(IllegalStateException("No room")))
        finder.ask("relay", "mac", "HOME") { "" }
        runCurrent()
        assertEquals(AgentFinder.Status(error = "No room"), finder.status("relay "))
        assertEquals(AgentFinder.Status(), finder.status("relays"))
        finder.ask("relay", "mac", "HOME") { "" }
        assertEquals(AgentFinder.Status(starting = true), finder.status("relay"))
    }

    @Test
    fun `a computer that tells no home folder says to update it`() = runTest {
        val finder = finder(options = { Result.success(offered.copy(home = null)) })
        finder.ask("relay", "mac", "HOME") { "" }
        runCurrent()
        assertTrue(finder.status("relay").error.orEmpty().contains("too old"))
        assertTrue(sent.isEmpty())
    }

    @Test
    fun `a computer without background creation is waited for`() = runTest {
        val finder = finder(started = Result.success(false))
        finder.ask("relay", "mac", "HOME") { "" }
        runCurrent()
        assertEquals(sent, waitedFor)
        assertNull(finder.attempt.value)
    }

    @Test
    fun `the search follows its creation until it opens or fails`() {
        val request = AskAgent.request("relay", "/Users/me", "codex", "")
        fun item(outcome: CreationOutcome?, offered: Boolean = false, of: NewWorkspaceRequest = request) =
            listOf(PendingCreation(1, "mac", "c1", of, "Find: relay", 0, "HOME", "opening", outcome = outcome, offered = offered))
        fun status(items: List<PendingCreation>) = AgentFinder.status("relay", null, items)
        assertTrue(status(item(null)).starting)
        assertTrue(status(item(CreationOutcome.Ready(Created(pane = "p1")))).starting)
        assertEquals(AgentFinder.Status(), status(item(CreationOutcome.Ready(Created(pane = "p1")), offered = true)))
        assertEquals(AgentFinder.Status(error = "No agent"), status(item(CreationOutcome.Failed("No agent"))))
        assertEquals(AgentFinder.Status(), status(item(null, of = request.copy(find = null))))
        assertEquals(AgentFinder.Status(), AgentFinder.status("other", null, item(null)))
    }

    @Test
    fun `it asks the filtered computer, else the last used, else the first connected`() {
        fun machine(device: String, status: MachineLinkState = MachineLinkState.ONLINE) =
            MachineState(Computer(device, device, emptyList(), Fingerprint("a".repeat(64))), status)
        val recent = RecentWorkspace.Made("b", RecentWorkspace("/b"))
        val machines = listOf(machine("a"), machine("b"), machine("c"), machine("d", MachineLinkState.OFFLINE))
        assertEquals("c", AgentFinder.computer("c", recent, machines))
        assertEquals("b", AgentFinder.computer(null, recent, machines))
        assertEquals("a", AgentFinder.computer(null, null, machines))
        assertEquals("a", AgentFinder.computer(null, recent.copy(device = "d"), machines))
        assertNull(AgentFinder.computer(null, recent, listOf(machine("d", MachineLinkState.OFFLINE))))
        assertNull(AgentFinder.computer(null, null, listOf(machine(DemoData.computers.first().device))))
    }
}
