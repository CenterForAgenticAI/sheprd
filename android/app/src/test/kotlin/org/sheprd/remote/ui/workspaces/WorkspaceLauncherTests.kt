package org.sheprd.remote.ui.workspaces

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.AgentChoice
import org.sheprd.remote.net.RemoteStatusException

class WorkspaceLauncherTests {
    private val agents = listOf("agy", "claude", "codex", "pi").map { AgentChoice(id = it, name = it) }

    @Test
    fun offersTheRecentAgentBesideTheTerminal() {
        val choice = LauncherAgents.of(agents, "codex")
        assertEquals("codex", choice.recent?.id)
        assertEquals(listOf("agy", "claude", "pi"), choice.others.map { it.id })
    }

    @Test
    fun fallsBackToTheFirstAgentWhenNoneOrAnUnknownOneWasStarted() {
        assertEquals("agy", LauncherAgents.of(agents, "").recent?.id)
        assertEquals("agy", LauncherAgents.of(agents, "gone").recent?.id)
        assertEquals(listOf("claude", "codex", "pi"), LauncherAgents.of(agents, null).others.map { it.id })
    }

    @Test
    fun previewsBadgesThatFitAndCountTheRest() {
        val four = LauncherAgents.of(agents + AgentChoice(id = "gemini", name = "gemini"), "agy")
        assertEquals(4, four.preview.size)
        assertEquals(0, four.unpreviewed)

        val many = LauncherAgents.of((1..9).map { AgentChoice(id = "a$it", name = "a$it") }, "a1")
        assertEquals(listOf("a2", "a3", "a4"), many.preview.map { it.id })
        assertEquals(5, many.unpreviewed)
    }

    @Test
    fun showsOnlyTheTerminalWithoutAgents() {
        val choice = LauncherAgents.of(emptyList(), "claude")
        assertNull(choice.recent)
        assertEquals(emptyList<AgentChoice>(), choice.others)
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class RetryUntilLoadedTests {
    @Test
    fun triesAgainAfterAFailureUntilTheAgentsLoad() = runTest {
        val answers = ArrayDeque(
            listOf(
                Result.failure(IOException("timeout")),
                Result.failure(IOException("reset")),
                Result.success(listOf("claude")),
            ),
        )
        val problems = mutableListOf<String?>()
        assertEquals(listOf("claude"), retryUntilLoaded({ answers.removeFirst() }, { problems += it.message }))
        assertEquals(listOf<String?>("timeout", "reset"), problems)
        assertEquals(6_000L, currentTime)
    }

    @Test
    fun saysItTriesAgainOnlyWhileItDoes() {
        assertEquals("Couldn't load agents, trying again: timeout", agentsProblemText(loading = true, "timeout"))
        assertEquals("Couldn't refresh agents: timeout", agentsProblemText(loading = false, "timeout"))
    }

    @Test
    fun saysNothingOfALoadThatWasCancelled() = runTest {
        val problems = mutableListOf<Throwable>()
        val job = launch { retryUntilLoaded<Unit>({ runCatching { awaitCancellation() } }, { problems += it }) }
        runCurrent()
        job.cancelAndJoin()
        assertEquals(emptyList<Throwable>(), problems)
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class LauncherAgentsLoadTests {
    private val claude = listOf(AgentChoice(id = "claude", name = "Claude"))
    private val codex = listOf(AgentChoice(id = "codex", name = "Codex"))

    private fun answering(answers: List<Result<List<AgentChoice>>>): LauncherAgentsLoad {
        val left = ArrayDeque(answers)
        return LauncherAgentsLoad { left.removeFirst() }
    }

    @Test
    fun readsTheAgentsAgainOnEachConnection() = runTest {
        val launcher = answering(listOf(Result.success(claude), Result.success(codex)))
        launcher.follow()
        assertEquals(claude, launcher.agents)
        launcher.disconnected()
        assertEquals(claude, launcher.agents)
        launcher.follow()
        assertEquals(codex, launcher.agents)
    }

    @Test
    fun saysWhyTheFirstLoadFailsUntilItSucceeds() = runTest {
        val launcher = answering(listOf(Result.failure(IOException("timeout")), Result.success(claude)))
        val job = launch { launcher.follow() }
        runCurrent()
        assertEquals("timeout", launcher.problem)
        job.join()
        assertNull(launcher.problem)
        assertEquals(claude, launcher.agents)
    }

    @Test
    fun staysQuietWhenAReconnectFailsWithAgentsOffered() = runTest {
        val launcher = answering(listOf(Result.success(claude), Result.failure(IOException("reset")), Result.success(codex)))
        launcher.follow()
        val job = launch { launcher.follow() }
        runCurrent()
        assertNull(launcher.problem)
        assertEquals(claude, launcher.agents)
        job.join()
        assertEquals(codex, launcher.agents)
    }

    /** A pull held up until after the computer dropped and came back, ending with [late]. */
    private suspend fun TestScope.pullOutrunByAReconnect(late: Result<List<AgentChoice>>): LauncherAgentsLoad {
        val held = CompletableDeferred<Result<List<AgentChoice>>>()
        var loads = 0
        val launcher = LauncherAgentsLoad { if (++loads == 1) held.await() else Result.success(codex) }
        val pull = launch { launcher.refresh() }
        runCurrent()
        launcher.disconnected()
        launcher.follow()
        held.complete(late)
        pull.join()
        return launcher
    }

    @Test
    fun anOldPullNeverReplacesANewerAnswer() = runTest {
        assertEquals(codex, pullOutrunByAReconnect(Result.success(claude)).agents)
        val failed = pullOutrunByAReconnect(Result.failure(IOException("reset")))
        assertEquals(codex, failed.agents)
        assertNull(failed.problem)
    }

    @Test
    fun anOlderLoadNeverReplacesAPullOnTheSameConnection() = runTest {
        val held = CompletableDeferred<Result<List<AgentChoice>>>()
        var loads = 0
        val launcher = LauncherAgentsLoad { if (++loads == 1) held.await() else Result.success(codex) }
        val follow = launch { launcher.follow() }
        runCurrent()
        launcher.refresh()
        held.complete(Result.success(claude))
        follow.join()
        assertEquals(codex, launcher.agents)
    }

    @Test
    fun aFailedPullKeepsTheAgentsAndSaysWhy() = runTest {
        val launcher = answering(listOf(Result.success(claude), Result.failure(IOException()), Result.success(codex)))
        launcher.refresh()
        launcher.refresh()
        assertEquals(claude, launcher.agents)
        assertEquals("The computer did not answer.", launcher.problem)
        launcher.refresh()
        assertEquals(codex, launcher.agents)
        assertNull(launcher.problem)
    }
}

class WorktreeDeletionTests {
    @Test
    fun discardsOnlyWhenThereAreChanges() {
        val clean = WorktreeDeletion(0)
        assertFalse(clean.discards)
        assertEquals("Delete", clean.action)
        assertEquals("Delete this worktree?", clean.question)

        val dirty = WorktreeDeletion(3)
        assertTrue(dirty.discards)
        assertEquals("Discard Changes and Delete", dirty.action)
        assertTrue(dirty.consequence.startsWith("Its 3 uncommitted changes are lost"))
        assertTrue(WorktreeDeletion(1).consequence.startsWith("Its uncommitted change is lost"))
    }

    @Test
    fun offersDiscardOnlyAfterAConflictThatKeptChanges() {
        val conflict = RemoteStatusException(409, "The worktree has uncommitted changes")
        assertTrue(WorktreeDeletion.isConflict(conflict, discarded = false))
        assertFalse(WorktreeDeletion.isConflict(conflict, discarded = true))
        assertFalse(WorktreeDeletion.isConflict(RemoteStatusException(400, "Main checkout"), discarded = false))
        assertFalse(WorktreeDeletion.isConflict(IllegalStateException("offline"), discarded = false))
    }

    @Test
    fun showsTheRefusalBeforeTheDiscardWarning() {
        val retry = WorktreeDeletion(2, refusal = "The worktree has uncommitted changes")
        assertTrue(retry.discards)
        assertTrue(retry.consequence.startsWith("The worktree has uncommitted changes\n\nIts 2 uncommitted changes are lost"))
    }
}
