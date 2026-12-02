import Foundation

/// The issue a detail screen reads: where it lives and its number.
public struct IssueTarget: Hashable, Sendable {
    public var host: GitHubHost
    public var owner: String
    public var repo: String
    public var number: UInt64

    public init(host: GitHubHost, owner: String, repo: String, number: UInt64) {
        self.host = host
        self.owner = owner
        self.repo = repo
        self.number = number
    }

    public var repository: String { "\(owner)/\(repo)" }
}

/// An issue as its detail screen shows it: description with reactions,
/// labels, assignees, and the conversation timeline. Every remote text is
/// cleaned of control and direction characters, bounded, and rendered as
/// Markdown or plain text, never as HTML.
public struct IssueDetail: Hashable, Sendable {
    /// GitHub's opaque GraphQL node ID, used for toggling reactions on the
    /// issue description. Empty when absent or malformed.
    public var id: String
    public var number: UInt64
    public var title: String
    /// Its page on GitHub; empty when GitHub sent a non-`https` address.
    public var url: String
    /// `OWNER/REPO`.
    public var repository: String
    public var state: GitHubIssueState
    public var stateReason: GitHubIssueStateReason
    public var author: String?
    /// The description, Markdown; empty when there is none.
    public var body: String
    public var viewerCanReact: Bool
    public var reactions: [PullRequestDetail.ReactionGroup]
    public var createdAt: Date?
    public var labels: [GitHubIssueLabel]
    public var assignees: [String]
    /// Oldest first, as GitHub's conversation reads.
    public var timeline: [TimelineItem]
    /// Items before `timeline`'s first that were not read.
    public var earlierItems: Int

    public init(
        id: String = "",
        number: UInt64, title: String, url: String, repository: String,
        state: GitHubIssueState, stateReason: GitHubIssueStateReason = .none,
        author: String?, body: String,
        viewerCanReact: Bool = false, reactions: [PullRequestDetail.ReactionGroup] = [],
        createdAt: Date?, labels: [GitHubIssueLabel] = [], assignees: [String] = [],
        timeline: [TimelineItem] = [], earlierItems: Int = 0
    ) {
        self.id = id
        self.number = number
        self.title = title
        self.url = url
        self.repository = repository
        self.state = state
        self.stateReason = stateReason
        self.author = author
        self.body = body
        self.viewerCanReact = viewerCanReact
        self.reactions = reactions
        self.createdAt = createdAt
        self.labels = labels
        self.assignees = assignees
        self.timeline = timeline
        self.earlierItems = earlierItems
    }

    public var canReact: Bool { viewerCanReact && !id.isEmpty }

    /// A copy with `content` toggled locally for optimistic UI updates.
    public func togglingReaction(_ content: PullRequestDetail.ReactionContent) -> IssueDetail {
        var copy = self
        if let index = copy.reactions.firstIndex(where: { $0.content == content }) {
            if copy.reactions[index].viewerHasReacted {
                let next = copy.reactions[index].count - 1
                if next > 0 {
                    copy.reactions[index].count = next
                    copy.reactions[index].viewerHasReacted = false
                } else {
                    copy.reactions.remove(at: index)
                }
            } else {
                copy.reactions[index].count += 1
                copy.reactions[index].viewerHasReacted = true
            }
        } else {
            copy.reactions.append(.init(content: content, count: 1, viewerHasReacted: true))
        }
        return copy
    }

    public struct TimelineItem: Hashable, Sendable, Identifiable {
        public var id: String
        public var actor: String?
        public var date: Date?
        public var kind: Kind

        public init(id: String, actor: String?, date: Date?, kind: Kind) {
            self.id = id
            self.actor = actor
            self.date = date
            self.kind = kind
        }

        public enum Kind: Hashable, Sendable {
            case comment(body: String)
            case labeled(label: GitHubIssueLabel)
            case assigned(login: String)
            case crossReferenced(number: UInt64, title: String, isPullRequest: Bool)
            case closed(reason: GitHubIssueStateReason)
            case reopened
        }
    }
}

/// What an issue detail read found, stamped with the viewer login so
/// viewer-scoped actions (toggling reactions) stay bound to that account.
public struct IssueReading: Hashable, Sendable {
    public var detail: IssueDetail
    public var viewerLogin: String?

    public init(detail: IssueDetail, viewerLogin: String? = nil) {
        self.detail = detail
        self.viewerLogin = viewerLogin
    }

    public func sameViewer(as other: IssueReading) -> Bool {
        switch (viewerLogin, other.viewerLogin) {
        case (nil, nil): true
        case let (a?, b?): a.caseInsensitiveCompare(b) == .orderedSame
        default: false
        }
    }
}
