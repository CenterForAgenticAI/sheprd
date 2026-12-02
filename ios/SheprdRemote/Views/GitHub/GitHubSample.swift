#if DEBUG
import Foundation
import SheprdGitHub
import SheprdRemoteCore

/// Made-up GitHub answers for screenshots with no computer or account:
/// `-gitHubDemo YES` fills the pull request lists and Settings > GitHub
/// (`-gitHubDemo signedIn` for the signed-in page), and `-gitHubSignIn
/// STEP` opens the sign-in sheet on a step.
enum GitHubSample {
    static var enabled: Bool { UserDefaults.standard.string(forKey: "gitHubDemo") != nil }
    private static var signedIn: Bool { UserDefaults.standard.string(forKey: "gitHubDemo") == "signedIn" }

    private static let host = GitHubHost("github.com")!
    private static let enterprise = GitHubHost("github.acme-corp.com")!

    private static func pull(
        _ owner: String, _ repo: String, _ number: UInt64, _ title: String, ago: TimeInterval,
        state: GitHubPullRequest.State = .open, draft: Bool = false, review: GitHubPullRequest.ReviewDecision = .none,
        author: String = "octocat",
        branch: String, checks: GitHubSearchPull.CheckCounts
    ) -> GitHubSearchPull {
        GitHubSearchPull(
            host: host, owner: owner, repo: repo, number: number, title: title, state: state, isDraft: draft, reviewDecision: review,
            author: author, updatedAt: .now.addingTimeInterval(-ago), headRefName: branch, headOwner: owner, checks: checks
        )
    }

    static var lists: PullRequestLists {
        if let bench = PullRequestsBench.lists { return bench }
        return PullRequestLists(
            mine: [
                pull("sheprd-labs", "sheprd", 1342, "Read pull requests on the phone with a lent GitHub sign-in", ago: 2400,
                     review: .changesRequested, branch: "feat/ios-native-github", checks: .init(failing: 2, pending: 1, passed: 5)),
                pull("sheprd-labs", "sheprd", 1338, "Keep the relay's dial keys after a restart", ago: 3 * 3600,
                     review: .approved, branch: "fix/relay-dial-keys", checks: .init(passed: 14)),
                pull("sheprd-labs", "herdr-site", 214, "Docs: GitHub on the phone", ago: 86400, draft: true,
                     branch: "docs/phone", checks: .init(pending: 2)),
                pull("sheprd-labs", "sheprd", 1301, "Group tabs by worktree in the iPad sidebar", ago: 2 * 86400,
                     review: .approved, branch: "feat/ipad-groups", checks: .init(passed: 14)),
                // Listed when the filter asks for merged or closed ones.
                pull("sheprd-labs", "sheprd", 1297, "Try a second relay per region", ago: 4 * 86400, state: .closed,
                     branch: "relay-pair", checks: .init(failing: 2, passed: 9)),
                pull("sheprd-labs", "herdr-site", 209, "Docs: pairing with a QR code", ago: 6 * 86400, state: .merged,
                     review: .approved, branch: "docs/qr", checks: .init(passed: 4)),
            ],
            reviewRequested: [
                pull("sheprd-labs", "sheprd", 1345, "Teleport: carry checkpoints across hosts", ago: 720, author: "hubot",
                     branch: "feat/teleport-checkpoints", checks: .init(pending: 3, passed: 9)),
                pull("sheprd-labs", "sheprd-apns", 57, "Rotate the provider token before it expires", ago: 2 * 3600, author: "monalisa",
                     branch: "rotate-token", checks: .init(failing: 1, passed: 6)),
                pull("octo-org", "infra", 902, "Bump relay droplets to 2 vCPU", ago: 5 * 3600, author: "dependabot",
                     branch: "dependabot/droplets", checks: .init(passed: 4)),
            ],
            states: Set(PullRequestFilter.State.allCases)
        )
    }

    static var issueLists: IssueLists {
        func issue(
            _ owner: String, _ repo: String, _ number: UInt64, _ title: String, ago: TimeInterval,
            state: GitHubIssueState = .open, stateReason: GitHubIssueStateReason = .none,
            author: String = "octocat", assignees: [String] = [],
            labels: [(String, String)] = [], comments: Int = 0,
            assigned: Bool = false, created: Bool = false
        ) -> GitHubSearchIssue {
            GitHubSearchIssue(
                host: host, owner: owner, repo: repo, number: number, title: title,
                state: state, stateReason: stateReason, author: author, assignees: assignees,
                labels: labels.map { GitHubIssueLabel(name: $0.0, color: $0.1) },
                commentCount: comments, updatedAt: .now.addingTimeInterval(-ago),
                isAssignedToMe: assigned, isCreatedByMe: created
            )
        }
        return IssueLists(
            items: [
                issue("sheprd-labs", "sheprd", 1408, "Add GitHub issues tab and worktree creation on iOS", ago: 1500,
                      author: "octocat", assignees: ["octocat"], labels: [("ios", "0a84ff"), ("enhancement", "a371f7")],
                      comments: 4, assigned: true, created: true),
                issue("sheprd-labs", "sheprd", 1402, "Search field loses focus when computer reconnects", ago: 3600,
                      author: "hubot", labels: [("bug", "d73a4a"), ("ios", "0a84ff")], comments: 2),
                issue("sheprd-labs", "sheprd", 1395, "Relay reconnect drops queued terminal resize on wake", ago: 3 * 3600,
                      author: "hubot", assignees: ["octocat"], labels: [("bug", "d73a4a"), ("relay", "fbca04")],
                      comments: 7, assigned: true),
                issue("sheprd-labs", "herdr-site", 221, "Document private relay token rotation", ago: 86400,
                      author: "monalisa", assignees: ["octocat"], labels: [("docs", "0075ca")],
                      comments: 1, assigned: true),
                issue("sheprd-labs", "sheprd", 1389, "Surface VM reservation owner in machine list", ago: 2 * 86400,
                      author: "octocat", labels: [("enhancement", "a371f7")], comments: 3, created: true),
                issue("sheprd-labs", "sheprd-apns", 61, "Alert when APNs signing key is within 30 days", ago: 4 * 86400,
                      author: "octocat", labels: [("ops", "e99695")], comments: 0, created: true),
                issue("sheprd-labs", "sheprd", 1360, "Keep pull request filter selection across restarts", ago: 6 * 86400,
                      state: .closed, stateReason: .completed, author: "octocat", labels: [("ios", "0a84ff")],
                      comments: 5, created: true),
            ],
            states: Set(IssueFilter.State.allCases)
        )
    }

    /// Workspaces carrying some of the sample branches.
    static var computers: [ComputerWorkspaces] {
        guard enabled else { return [] }
        func workspace(_ repo: String, _ branch: String) -> Home.Workspace? {
            let json = #"{"id":"\#(branch)","label":"\#(branch)","cwd":"/","chats":[],"terminals":[],"github":{"host":"github.com","owner":"sheprd-labs","repo":"\#(repo)","branch":"\#(branch)"}}"#
            return try? JSONDecoder().decode(Home.Workspace.self, from: Data(json.utf8))
        }
        return [
            ComputerWorkspaces(device: "sample-mbp", computer: "MacBook Pro", workspaces: [workspace("sheprd", "feat/ios-native-github")].compactMap { $0 }),
            ComputerWorkspaces(device: "sample-studio", computer: "studio", workspaces: [workspace("sheprd", "fix/relay-dial-keys")].compactMap { $0 }),
            ComputerWorkspaces(device: "sample-build", computer: "build-01", workspaces: [workspace("sheprd", "feat/teleport-checkpoints")].compactMap { $0 }),
        ]
    }

    static func settings() -> [GitHubHostAccount]? {
        guard enabled else { return nil }
        let lent = GitHubHostAccount.Lent(login: "octocat", computer: "MacBook Pro", source: .sheprd, expiresAt: .now.addingTimeInterval(6 * 3600 + 60))
        let github = GitHubHostAccount(
            host: host,
            own: signedIn ? .init(login: "octocat", expiresAt: .now.addingTimeInterval(7 * 3600 + 60), access: .installed) : nil,
            lent: lent
        )
        let acme = GitHubHostAccount(host: enterprise, lent: .init(login: "octocat-acme", computer: "studio", source: .gh, expiresAt: nil))
        return [github, acme]
    }

    static let organizations = [
        GitHubOrganization(login: "sheprd-labs", access: .all),
        GitHubOrganization(login: "octo-org", access: .publicOnly),
    ]
}
#endif
