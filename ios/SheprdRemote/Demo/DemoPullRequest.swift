import Foundation
import SheprdGitHub
import SheprdRemoteCore

/// The demo's pull request, #412 on the forecast workspace: its
/// conversation and the files it changes, as the pull request screen shows
/// one GitHub answered, with no account and nothing sent. The demo issue
/// detail's counterpart for App Review.
enum DemoPullRequest {
    static let number: UInt64 = 412
    /// Its page in the demo's home, which no GitHub account owns.
    static let url = "https://example.com/forecast/pull/412"
    private static let title = "Reload the forecast widget after a background fetch"

    /// Where the screen reads it from; nothing is ever asked there.
    static let target = GitHubHost("github.com").map {
        PullRequestTarget(host: $0, owner: "sheprd-demo", repo: "forecast", number: number)
    }

    static let summary = PullRequestSummary(number: number, title: title, url: url, author: "octocat")

    /// Whether `pullRequest`, in a workspace of `device`, is this one.
    static func shows(_ pullRequest: Home.PullRequest, on device: String) -> Bool {
        DemoFleet.owns(device) && pullRequest.number == number
    }

    /// What the screen shows for `target`; nil for any other pull request.
    static func reading(_ target: PullRequestTarget) -> PullRequestReading? {
        guard target == Self.target else { return nil }
        let files = DemoData.changes.files.map { PullRequestFile(file: $0, diff: DemoData.fileDiff(path: $0.path)) }
        return PullRequestReading(detail: detail(files: files), files: PullRequestFiles(files: files, truncated: false))
    }

    private static func detail(files: [PullRequestFile]) -> PullRequestDetail {
        let ago = { (seconds: TimeInterval) in Date.now.addingTimeInterval(-seconds) }
        return PullRequestDetail(
            id: "PR_demo_412", number: number, title: title, url: url, repository: "sheprd-demo/forecast",
            state: .open, isDraft: false, reviewDecision: .approved, author: "octocat",
            body: """
            The widget showed the forecast from when it was added until the app opened again.

            - The timeline provider reads the latest forecast the background fetch stored.
            - It asks to reload 15 minutes later, after the next fetch.
            - Two new tests cover a stale and a fresh forecast.
            """,
            reactions: [.init(content: .thumbsUp, count: 2, viewerHasReacted: false)],
            baseRef: "main", headRef: "fix/widget-refresh", createdAt: ago(5 * 3600),
            additions: files.reduce(0) { $0 + ($1.file.added ?? 0) },
            deletions: files.reduce(0) { $0 + ($1.file.removed ?? 0) },
            changedFiles: files.count,
            reviewers: [.init(name: "hubot", verdict: .approved)],
            timeline: [
                .init(id: "demo-rr", actor: "octocat", date: ago(4.8 * 3600), kind: .reviewRequested(reviewer: "hubot")),
                .init(id: "demo-r1", actor: "hubot", date: ago(2 * 3600), kind: .review(
                    verdict: .commented, body: "Does it still reload when the fetch fails?",
                    comments: [.init(path: "Widgets/ForecastWidget.swift", line: 16, body: "Maybe keep the placeholder's 15 minutes here too.")],
                    more: 0
                )),
                .init(id: "demo-c1", actor: "octocat", date: ago(80 * 60),
                      kind: .commit(oid: "8c41d2e", headline: "fix(widget): reload after a failed fetch too")),
                .init(id: "demo-ic1", actor: "octocat", date: ago(75 * 60),
                      kind: .comment(body: "It does now: a failed fetch keeps the last forecast and still asks again in 15 minutes.")),
                .init(id: "demo-r2", actor: "hubot", date: ago(40 * 60), kind: .review(
                    verdict: .approved, body: "Looks good. Thanks for the tests.", comments: [], more: 0
                )),
            ],
            earlierItems: 0
        )
    }
}
