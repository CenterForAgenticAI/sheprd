package org.sheprd.github

import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Home
import org.sheprd.model.SheprdJson

class IssueModelsTests {
    @Test
    fun filtersSearchesAndSortsIssues() {
        val lists = IssueDemoData.demoLists
        assertEquals(5, lists.items.size)

        val openOnly = lists.filtered(IssueFilter())
        assertEquals(4, openOnly.items.size)
        assertTrue(openOnly.items.all { it.state == GitHubIssueState.OPEN })

        val closedOnly = lists.filtered(IssueFilter(states = setOf(IssueFilter.State.CLOSED)))
        assertEquals(1, closedOnly.items.size)
        assertEquals(398L, closedOnly.items.first().number)

        val assigned = lists.filtered(IssueFilter(scope = IssueFilter.Scope.ASSIGNED))
        assertEquals(3, assigned.items.size)
        assertTrue(assigned.items.all { it.isAssignedToMe })

        val created = lists.filtered(IssueFilter(scope = IssueFilter.Scope.CREATED))
        assertEquals(1, created.items.size)
        assertEquals(419L, created.items.first().number)

        val repoFiltered = lists.filtered(IssueFilter(repository = "sheprd-labs/website"))
        assertEquals(1, repoFiltered.items.size)
        assertEquals(91L, repoFiltered.items.first().number)

        val searched = openOnly.matching("#409 relay")
        assertEquals(1, searched.items.size)
        assertEquals(409L, searched.items.first().number)

        val byComments = openOnly.sorted(IssueSort.COMMENTS)
        assertEquals(409L, byComments.items.first().number)
        assertEquals(7, byComments.items.first().commentCount)
    }

    @Test
    fun togglingLastStateKeepsFilterNonEmpty() {
        val standard = IssueFilter()
        assertTrue(standard.isStandard)
        assertEquals(setOf(IssueFilter.State.OPEN), standard.togglingState(IssueFilter.State.OPEN).effectiveStates)

        val both = standard.togglingState(IssueFilter.State.CLOSED)
        assertEquals(setOf(IssueFilter.State.OPEN, IssueFilter.State.CLOSED), both.effectiveStates)
        assertFalse(both.isStandard)

        val onlyClosed = both.togglingState(IssueFilter.State.OPEN)
        assertEquals(setOf(IssueFilter.State.CLOSED), onlyClosed.effectiveStates)
    }

    @Test
    fun issueBranchSlugAndWorktreeMatching() {
        val issue = GitHubIssueSummary(
            owner = "sheprd-labs",
            repo = "sheprd",
            number = 1408,
            title = "Add GitHub Issues tab & Worktree creation!!",
        )
        assertEquals("1408-add-github-issues-tab-worktree-creation", issue.issueBranch)

        assertTrue(IssueWorktrees.branchMatches("1408", "1408"))
        assertTrue(IssueWorktrees.branchMatches("1408-slug", "1408"))
        assertTrue(IssueWorktrees.branchMatches("feat/1408-slug", "1408"))
        assertTrue(IssueWorktrees.branchMatches("agent/gh-1408-slug", "1408"))
        assertTrue(IssueWorktrees.branchMatches("issue-1408-fix", "1408"))
        assertFalse(IssueWorktrees.branchMatches("feat/14080-other", "1408"))

        val worktrees = IssueWorktrees(issue)
        val mainCheckout = Home.Workspace(
            id = "ws-main",
            label = "sheprd",
            cwd = "/Users/dev/sheprd",
            worktree = Home.Worktree(key = "k1", label = "sheprd", linked = false),
            github = Home.GitHubRepository(host = "github.com", owner = "sheprd-labs", name = "sheprd", branch = "main"),
        )
        val issueWorktree = Home.Workspace(
            id = "ws-issue",
            label = "worktree",
            cwd = "/Users/dev/.herdr/worktrees/1408",
            worktree = Home.Worktree(key = "k2", label = "sheprd", linked = true),
            github = Home.GitHubRepository(host = "github.com", owner = "sheprd-labs", name = "sheprd", branch = "feat/1408-issues"),
        )
        val labelMatch = Home.Workspace(
            id = "ws-label",
            label = "#1408 Android issues",
            cwd = "/Users/dev/.herdr/worktrees/alt",
            worktree = Home.Worktree(key = "k3", label = "sheprd", linked = true),
            github = Home.GitHubRepository(host = "github.com", owner = "sheprd-labs", name = "sheprd", branch = "worktree/calm-river"),
        )
        val comp = ComputerWorkspaces("dev1", "Studio", listOf(issueWorktree, mainCheckout, labelMatch))

        assertEquals("ws-main", worktrees.checkout(comp)?.id)
        val places = worktrees.workspacePlaces(listOf(comp))
        assertEquals(listOf("ws-issue", "ws-label"), places.map { it.workspace })
        assertEquals(listOf("Studio"), worktrees.repoComputers(listOf(comp)))
    }

    @Test
    fun issuePromptOnlyIncludesNumberRepoAndHttpsUrl() {
        assertEquals(
            "Work on GitHub issue #42 in sheprd-labs/sheprd.\nhttps://github.com/sheprd-labs/sheprd/issues/42",
            IssueWorktrees.issuePrompt(42, "sheprd-labs/sheprd", "https://github.com/sheprd-labs/sheprd/issues/42"),
        )
        assertEquals(
            "Work on GitHub issue #42 in sheprd-labs/sheprd.",
            IssueWorktrees.issuePrompt(42, "sheprd-labs/sheprd", "javascript:alert(1)"),
        )
    }

    @Test
    fun issuePromptFillsACustomTemplate() {
        assertEquals(
            "Fix #7 ({repo}) of o/r: https://github.com/o/r/issues/7, then #7 again",
            IssueWorktrees.issuePrompt(
                7,
                "o/r",
                "https://github.com/o/r/issues/7",
                template = "  Fix #{number} ({repo}) of {repository}: {url}, then #{number} again\n",
            ),
        )
        assertEquals("Look at", IssueWorktrees.issuePrompt(7, "o/r", null, template = "Look at {url}"))
    }

    @Test
    fun parsesAndMergesIssueSearchGraphQLResponse() {
        val spec = GitHubClient.buildIssueSearchSpec(
            states = setOf(IssueFilter.State.OPEN),
            repositories = listOf("sheprd-labs/sheprd", "bad/repo/name"),
            searchesRecent = true,
        )
        assertEquals(
            "is:issue is:open repo:sheprd-labs/sheprd archived:false sort:updated-desc",
            spec.variables["recent"],
        )

        val json = """
            {
              "data": {
                "viewer": { "login": "octocat" },
                "recent": {
                  "issueCount": 12,
                  "nodes": [
                    {
                      "number": 101,
                      "title": "Fix \u202Ebidi\u0007 title",
                      "state": "OPEN",
                      "stateReason": null,
                      "updatedAt": "2026-12-06T12:00:00Z",
                      "author": { "login": "hubot" },
                      "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                      "labels": { "nodes": [{ "name": "bug", "color": "#D73A4A" }, { "name": "bad", "color": "zzz" }] },
                      "assignees": { "nodes": [{ "login": "octocat" }] },
                      "comments": { "totalCount": 3 }
                    }
                  ]
                },
                "assigned": {
                  "issueCount": 1,
                  "nodes": [
                    {
                      "number": 101,
                      "title": "Fix title",
                      "state": "OPEN",
                      "updatedAt": "2026-12-06T12:00:00Z",
                      "author": { "login": "hubot" },
                      "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                      "labels": { "nodes": [] },
                      "assignees": { "nodes": [{ "login": "octocat" }] },
                      "comments": { "totalCount": 3 }
                    }
                  ]
                },
                "created": {
                  "issueCount": 1,
                  "nodes": [
                    {
                      "number": 102,
                      "title": "Newer created issue",
                      "state": "OPEN",
                      "updatedAt": "2026-12-06T13:00:00Z",
                      "author": { "login": "octocat" },
                      "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                      "labels": { "nodes": [] },
                      "assignees": { "nodes": [] },
                      "comments": { "totalCount": 0 }
                    }
                  ]
                }
              }
            }
        """.trimIndent()
        val root = SheprdJson.parseToJsonElement(json).jsonObject
        val lists = GitHubClient.parseIssueSearchResponse(root, "github.com", spec, setOf(IssueFilter.State.OPEN))

        assertEquals(2, lists.items.size)
        assertEquals(12, lists.total)
        // Sorted most recently updated first
        assertEquals(102L, lists.items[0].number)
        assertTrue(lists.items[0].isCreatedByMe)
        assertFalse(lists.items[0].isAssignedToMe)

        val item101 = lists.items[1]
        assertEquals(101L, item101.number)
        assertEquals("Fix bidi title", item101.title)
        assertTrue(item101.isAssignedToMe)
        assertEquals("d73a4a", item101.labels[0].validColor)
        assertNull(item101.labels[1].validColor)
    }

    @Test
    fun parsesIssueDetailAndTogglesReactions() {
        val json = """
            {
              "data": {
                "repository": {
                  "nameWithOwner": "sheprd-labs/sheprd",
                  "issue": {
                    "id": "I_kwDO123",
                    "number": 55,
                    "title": "Android GitHub tab",
                    "url": "https://github.com/sheprd-labs/sheprd/issues/55",
                    "state": "OPEN",
                    "stateReason": null,
                    "body": "Body text",
                    "createdAt": "2026-12-01T10:00:00Z",
                    "viewerCanReact": true,
                    "reactionGroups": [
                      { "content": "THUMBS_UP", "viewerHasReacted": true, "reactors": { "totalCount": 2 } },
                      { "content": "HEART", "viewerHasReacted": false, "reactors": { "totalCount": 0 } }
                    ],
                    "author": { "login": "penso" },
                    "labels": { "nodes": [{ "name": "android", "color": "3ddc84" }] },
                    "assignees": { "nodes": [{ "login": "penso" }] },
                    "timelineItems": {
                      "totalCount": 5,
                      "pageInfo": { "hasPreviousPage": true },
                      "nodes": [
                        { "__typename": "IssueComment", "id": "c1", "author": { "login": "maya" }, "createdAt": "2026-12-02T10:00:00Z", "body": "Looks good" },
                        { "__typename": "CrossReferencedEvent", "id": "x1", "actor": { "login": "maya" }, "createdAt": "2026-12-02T11:00:00Z", "source": { "__typename": "PullRequest", "number": 99, "title": "Add issues" } },
                        { "__typename": "ClosedEvent", "id": "cl1", "actor": { "login": "penso" }, "createdAt": "2026-12-03T10:00:00Z", "stateReason": "COMPLETED" }
                      ]
                    }
                  }
                }
              }
            }
        """.trimIndent()
        val root = SheprdJson.parseToJsonElement(json).jsonObject
        val detail = GitHubClient.parseIssueDetailResponse(root, "github.com", "sheprd-labs", "sheprd")

        assertTrue(detail.canReact)
        assertEquals(2, detail.earlierItems)
        assertEquals(1, detail.reactions.size)
        assertEquals(3, detail.timeline.size)
        assertTrue(detail.timeline[0].kind is IssueTimelineItem.Kind.Comment)
        assertTrue(detail.timeline[1].kind is IssueTimelineItem.Kind.CrossReferenced)
        assertTrue(detail.timeline[2].kind is IssueTimelineItem.Kind.Closed)

        val toggledOff = detail.togglingReaction(ReactionContent.THUMBS_UP)
        assertEquals(1, toggledOff.reactions.first().count)
        assertFalse(toggledOff.reactions.first().viewerHasReacted)

        val addedRocket = detail.togglingReaction(ReactionContent.ROCKET)
        assertNotNull(addedRocket.reactions.firstOrNull { it.content == ReactionContent.ROCKET && it.count == 1 })
    }

    @Test
    fun parsesContributedRepositoriesResponse() {
        val json = """
            {
              "data": {
                "viewer": {
                  "repositoriesContributedTo": {
                    "nodes": [
                      { "nameWithOwner": "sheprd-labs/sheprd" }
                    ]
                  }
                },
                "r0": { "nameWithOwner": "sheprd-labs/sheprd", "viewerPermission": "READ" },
                "r1": { "nameWithOwner": "other/oss", "viewerPermission": "READ" },
                "r2": { "nameWithOwner": "team/app", "viewerPermission": "WRITE" }
              }
            }
        """.trimIndent()
        val root = SheprdJson.parseToJsonElement(json).jsonObject
        val repos = listOf("sheprd-labs/sheprd", "other/oss", "team/app")
        val kept = GitHubClient.parseContributedResponse(root, repos)
        assertEquals(listOf("sheprd-labs/sheprd", "team/app"), kept)
    }

    @Test
    fun parsesNullAuthorsAndActorsWithoutThrowing() {
        val spec = GitHubClient.buildIssueSearchSpec(
            states = IssueFilter.openStates,
            repositories = listOf("sheprd-labs/sheprd"),
            searchesRecent = true,
        )
        val searchJson = """
            {
              "data": {
                "viewer": { "login": "penso" },
                "assigned": {
                  "issueCount": 1,
                  "nodes": [
                    {
                      "number": 77,
                      "title": "Ghost author issue",
                      "state": "OPEN",
                      "stateReason": null,
                      "updatedAt": "2026-12-01T10:00:00Z",
                      "author": null,
                      "repository": { "name": "sheprd", "owner": { "login": "sheprd-labs" } },
                      "labels": null,
                      "assignees": { "nodes": [null, { "login": "penso" }] },
                      "comments": null
                    }
                  ]
                },
                "created": { "issueCount": 0, "nodes": [] },
                "recent": { "issueCount": 1, "nodes": [] }
              }
            }
        """.trimIndent()
        val list = GitHubClient.parseIssueSearchResponse(
            SheprdJson.parseToJsonElement(searchJson).jsonObject,
            "github.com",
            spec,
            IssueFilter.openStates,
        )
        assertEquals(1, list.items.size)
        assertNull(list.items.first().author)
        assertEquals(listOf("penso"), list.items.first().assignees)

        val detailJson = """
            {
              "data": {
                "repository": {
                  "nameWithOwner": "sheprd-labs/sheprd",
                  "issue": {
                    "id": "I_kwDO77",
                    "number": 77,
                    "title": "Ghost author issue",
                    "url": "https://github.com/sheprd-labs/sheprd/issues/77",
                    "state": "OPEN",
                    "stateReason": null,
                    "body": "Body",
                    "createdAt": "2026-12-01T10:00:00Z",
                    "viewerCanReact": false,
                    "reactionGroups": null,
                    "author": null,
                    "labels": null,
                    "assignees": null,
                    "timelineItems": {
                      "totalCount": 3,
                      "pageInfo": null,
                      "nodes": [
                        { "__typename": "IssueComment", "id": "c1", "author": null, "createdAt": "2026-12-02T10:00:00Z", "body": "Ghost comment" },
                        { "__typename": "AssignedEvent", "id": "a1", "actor": null, "assignee": null, "createdAt": "2026-12-02T11:00:00Z" },
                        { "__typename": "ClosedEvent", "id": "cl1", "actor": null, "createdAt": "2026-12-02T12:00:00Z", "stateReason": "COMPLETED" }
                      ]
                    }
                  }
                }
              }
            }
        """.trimIndent()
        val detail = GitHubClient.parseIssueDetailResponse(
            SheprdJson.parseToJsonElement(detailJson).jsonObject,
            "github.com",
            "sheprd-labs",
            "sheprd",
        )
        assertNull(detail.author)
        assertEquals(2, detail.timeline.size)
        assertNull(detail.timeline[0].actor)
        assertNull(detail.timeline[1].actor)
    }
}
