package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChatPullRequestTests {
    private val transcript = Transcript(
        agent = "Claude",
        pullRequests = listOf(1L, 2L, 3L).map { ChatPullRequest(listOf(ChatPullRequest.Action.PUSHED), it, "o/r") },
    )

    @Test
    fun onlyTheBranchsPullRequestIsTheChatsOwn() {
        val (own, mentioned) = transcript.pullRequests("https://github.com/O/R/pull/2")
        assertEquals(listOf(ChatPullRequest.Action.PUSHED), own?.actions)
        assertEquals(listOf(3L, 1L), mentioned.map { it.number })
        // The agent need not have touched it.
        assertEquals(9L, transcript.pullRequests("https://github.com/o/r/pull/9").first?.number)
        val empty = Transcript(agent = "Claude")
        assertEquals(9L, empty.pullRequests("https://github.com/o/r/pull/9").first?.number)
        assertEquals(false, empty.hasActivityPanel)
        assertEquals(listOf(9L), empty.withPullRequest("https://github.com/o/r/pull/9").pullRequests.map { it.number })
        assertEquals(transcript, transcript.withPullRequest("https://github.com/o/r/pull/2"))
        assertEquals(empty, empty.withPullRequest(null))
    }

    @Test
    fun withoutOneEveryPullRequestIsMentioned() {
        for (page in listOf(null, "https://example.com/o/r/pull/2", "https://github.com/o/r/issues/2")) {
            val (own, mentioned) = transcript.pullRequests(page)
            assertNull(own)
            assertEquals(listOf(3L, 2L, 1L), mentioned.map { it.number })
        }
    }
}
