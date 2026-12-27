package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentActivity
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.ChatPullRequest
import org.sheprd.model.Home
import org.sheprd.model.Transcript

class AgentActivitySheetTests {
    private fun activity(kind: AgentActivityKind) = AgentActivity(callId = kind.wire, kind = kind, label = "x", startedMs = 1L)

    private fun pull(vararg actions: ChatPullRequest.Action) =
        ChatPullRequest(actions = actions.toList(), number = 7, repo = "Owner/Repo")

    private val known = listOf(
        GitHubPullSummary(owner = "owner", repo = "repo", number = 7, title = "Fix it", url = "u", tone = Home.PullRequest.Tone.READY),
    )

    @Test
    fun `every kind that opens the sheet has a section in it`() {
        AgentActivityKind.entries.forEach { kind ->
            val transcript = Transcript(agent = "Claude", activities = listOf(activity(kind)))
            assertTrue(transcript.hasActivityPanel)
            assertEquals(listOf(kind.section), ActivitySection.shown(transcript).map { it.kind })
        }
        assertEquals(emptyList<ActivitySection>(), ActivitySection.shown(Transcript(agent = "Claude")))
    }

    @Test
    fun `a pull request the phone read opens with its title and state`() {
        val summary = pull(ChatPullRequest.Action.PUSHED).summary(known)
        assertEquals("Fix it", summary?.title)
        assertEquals(Home.PullRequest.Tone.READY, summary?.tone)
    }

    @Test
    fun `an unlisted pull request still opens, and a malformed one does not`() {
        val summary = pull().summary(emptyList())
        assertEquals("Owner", summary?.owner)
        assertEquals("Repo", summary?.repo)
        assertEquals(Home.PullRequest.Tone.OTHER, summary?.tone)
        assertNull(ChatPullRequest(number = 7, repo = "nonsense").summary(known))
    }

    @Test
    fun `the link opened is the pull request named, whatever address the chat sent`() {
        val spoofed = ChatPullRequest(number = 7, repo = "Owner/Repo", url = "https://evil.example/pull/7")
        assertEquals("https://github.com/Owner/Repo/pull/7", spoofed.summary(emptyList())?.url)
        assertNull(ChatPullRequest(number = 7, repo = "Owner/Repo?x=").summary(emptyList()))
    }

    @Test
    fun `merged by the agent wins over an older read`() {
        assertEquals(Home.PullRequest.Tone.MERGED, pull(ChatPullRequest.Action.MERGED).summary(known)?.tone)
    }

    @Test
    fun `the caption says what the agent did`() {
        assertEquals("Owner/Repo", pull(ChatPullRequest.Action.OTHER).caption())
        assertEquals(
            "Owner/Repo · created, marked ready",
            pull(ChatPullRequest.Action.CREATED, ChatPullRequest.Action.READY).caption(),
        )
        assertEquals("Owner/Repo · viewed", pull(ChatPullRequest.Action.VIEWED).caption())
        assertEquals("Owner/Repo · merged", pull(ChatPullRequest.Action.VIEWED, ChatPullRequest.Action.MERGED).caption())
    }
}
