package org.sheprd.github

import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Home
import org.sheprd.model.SheprdJson

class GitHubListsTests {
    @Test
    fun filtersSearchesAndSortsPullRequestLists() {
        val lists = GitHubClient.demoLists
        assertEquals(2, lists.mine.size)
        assertEquals(1, lists.reviewRequested.size)

        val noDrafts = lists.filtered(PullRequestFilter(includeDrafts = false))
        assertEquals(1, noDrafts.mine.size)

        val searched = lists.matching("widget")
        assertEquals(1, searched.mine.size)
        assertEquals(1, searched.reviewRequested.size)

        val sorted = lists.sorted(PullRequestSort.ATTENTION)
        assertEquals(Home.PullRequest.Tone.WAITING, sorted.mine.first().tone)
    }

    private val client = GitHubClient()

    private fun node(number: Int, state: String = "OPEN", draft: Boolean = false, checks: String = "SUCCESS", review: String? = null) =
        """{"number":$number,"title":"PR $number","url":"https://github.com/o/r/pull/$number","state":"$state","isDraft":$draft,""" +
            """"reviewDecision":${review?.let { "\"$it\"" }},"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"$checks"}}}]}}"""

    private fun read(vararg nodes: String?): List<GitHubPullSummary> {
        val fields = nodes.withIndex().joinToString(",") { (index, node) -> """"p$index":$node""" }
        val root = SheprdJson.parseToJsonElement("""{"data":{"repository":{$fields}}}""").jsonObject
        return client.parsePullsResponse(root, "github.com", "o", "r", nodes.indices.map { it + 1L })
    }

    @Test
    fun pullsReadByNumberTakeTheDesktopsTones() {
        val found = read(
            node(1, state = "MERGED"),
            node(2, state = "CLOSED"),
            node(3, draft = true, checks = "FAILURE"),
            node(4, draft = true, checks = "PENDING"),
            node(5),
            node(6, review = "REVIEW_REQUIRED"),
        )
        assertEquals(
            listOf(
                Home.PullRequest.Tone.MERGED,
                Home.PullRequest.Tone.ATTENTION,
                Home.PullRequest.Tone.ATTENTION,
                Home.PullRequest.Tone.WAITING,
                Home.PullRequest.Tone.READY,
                Home.PullRequest.Tone.WAITING,
            ),
            found.map { it.tone },
        )
    }

    @Test
    fun aMissingPullLeavesTheOthersAndAnUnreadableRepositoryFails() {
        assertEquals(listOf(1L, 3L), read(node(1), null, node(3)).map { it.number })
        val refused = SheprdJson.parseToJsonElement("""{"data":{"repository":null},"errors":[{"message":"gone"}]}""").jsonObject
        assertThrows(IllegalStateException::class.java) { client.parsePullsResponse(refused, "github.com", "o", "r", listOf(1L)) }
    }

    @Test
    fun pullNumbersTravelAsVariables() {
        val query = client.pullsQuery(2)
        assertTrue(query.contains("\$repo: String!, \$p0: Int!, \$p1: Int!"))
        assertTrue(query.contains("p1: pullRequest(number: \$p1)"))
    }

    @Test
    fun makingRoomKeepsTheShownChatsMergedPulls() {
        fun pull(number: Int, state: String = "OPEN", owner: String = "o") =
            GitHubPullSummary(owner = owner, repo = "r", number = number.toLong(), title = "t", url = "u", state = state)
        val full = emptyMap<String, GitHubPullSummary>()
            .keeping(listOf(pull(1, "MERGED")) + (2..MENTIONED_PULLS_KEPT).map { pull(it) }, shown = emptyList())
        assertEquals(MENTIONED_PULLS_KEPT, full.size)
        val next = MENTIONED_PULLS_KEPT + 1
        val kept = full.keeping(listOf(pull(next)), shown = listOf(pull(1, owner = "O"), pull(next)))
        assertEquals(setOf(1L, next.toLong()), kept.values.mapTo(HashSet()) { it.number })
        assertEquals("MERGED", kept.values.first { it.number == 1L }.state)
    }
}
