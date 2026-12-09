package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ChatPullRequestTests {
    private fun pull(number: Long, vararg actions: ChatPullRequest.Action) =
        ChatPullRequest(actions.toList(), number, "o/r")

    @Test
    fun pullRequestsOnlyReadAreListedLast() {
        val viewed = ChatPullRequest.Action.VIEWED
        val transcript = Transcript(
            agent = "Claude",
            pullRequests = listOf(
                pull(1, viewed, ChatPullRequest.Action.MERGED),
                pull(2),
                pull(3, viewed),
                pull(4, ChatPullRequest.Action.PUSHED),
            ),
        )
        assertEquals(listOf(4L, 2L, 1L, 3L), transcript.listedPullRequests.map { it.number })
    }
}
