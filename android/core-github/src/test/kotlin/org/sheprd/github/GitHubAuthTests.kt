package org.sheprd.github

import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.SheprdJson

class GitHubAuthTests {
    @Test
    fun parsePullListsHandlesNullStatusCheckRollupAndNullAuthor() {
        val raw = """
            {
              "data": {
                "mine": {
                  "issueCount": 1,
                  "nodes": [
                    {
                      "number": 42,
                      "title": "PR without CI checks",
                      "url": "https://github.com/sheprd-labs/sheprd/pull/42",
                      "isDraft": false,
                      "state": "OPEN",
                      "additions": 10,
                      "deletions": 2,
                      "updatedAt": "2026-12-06T12:00:00Z",
                      "createdAt": "2026-12-06T11:00:00Z",
                      "headRefName": "feat/no-ci",
                      "author": null,
                      "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                      "comments": { "totalCount": 0 },
                      "reviewDecision": null,
                      "mergeStateStatus": "CLEAN",
                      "commits": { "nodes": [ { "commit": { "statusCheckRollup": null } } ] }
                    }
                  ]
                },
                "requested": { "issueCount": 0, "nodes": [] }
              }
            }
        """.trimIndent()
        val parsed = GitHubClient().parsePullListsResponse(SheprdJson.parseToJsonElement(raw).jsonObject, "github.com")
        assertEquals(1, parsed.mine.size)
        assertEquals(42L, parsed.mine.first().number)
        assertEquals("", parsed.mine.first().author)
    }
    @Test
    fun leaseAnswerDecodesDaemonWireFormatWithUnixSeconds() {
        val json = """{"host":"github.com","login":"octocat","token":"ghu_abc","expires_at":1800000000,"source":"sheprd"}"""
        val lease = SheprdJson.decodeFromString(LeaseAnswer.serializer(), json)
        assertEquals("github.com", lease.host)
        assertEquals("octocat", lease.login)
        assertEquals("ghu_abc", lease.token)
        assertEquals(1800000000_000L, lease.expiresAtMs)
        assertEquals("sheprd", lease.source)
    }

    @Test
    fun leaseAnswerHandlesNonExpiringGhToken() {
        val json = """{"host":"github.com","login":"octocat","token":"gho_xyz","source":"gh"}"""
        val lease = SheprdJson.decodeFromString(LeaseAnswer.serializer(), json)
        assertEquals("gho_xyz", lease.token)
        assertNull(lease.expiresAtMs)
        assertEquals("gh", lease.source)
    }

    @Test
    fun oauthParserHandlesPendingSlowDownExpiredDeniedAndAuthorized() {
        assertEquals(
            DeviceFlowPollResult.Pending,
            GitHubAuthClient.parseOAuthTokenResponse(200, """{"error":"authorization_pending"}"""),
        )
        assertEquals(
            DeviceFlowPollResult.SlowDown(10),
            GitHubAuthClient.parseOAuthTokenResponse(200, """{"error":"slow_down","interval":10}"""),
        )
        assertEquals(
            DeviceFlowPollResult.Expired,
            GitHubAuthClient.parseOAuthTokenResponse(200, """{"error":"expired_token"}"""),
        )
        assertEquals(
            DeviceFlowPollResult.Denied,
            GitHubAuthClient.parseOAuthTokenResponse(200, """{"error":"access_denied"}"""),
        )
        val rejected = GitHubAuthClient.parseOAuthTokenResponse(
            200,
            """{"error":"bad_refresh_token"}""",
            refreshing = true,
        )
        assertTrue(rejected is DeviceFlowPollResult.RefreshRejected)

        val auth = GitHubAuthClient.parseOAuthTokenResponse(
            200,
            """{"access_token":"ghu_123","refresh_token":"ghr_456","expires_in":28800,"token_type":"bearer"}""",
        ) as DeviceFlowPollResult.Authorized
        assertEquals("ghu_123", auth.accessToken)
        assertEquals("ghr_456", auth.refreshToken)
        assertEquals(28800, auth.expiresInSec)
    }
}
