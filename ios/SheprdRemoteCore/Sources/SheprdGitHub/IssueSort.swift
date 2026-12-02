import Foundation

/// How the GitHub tab's Issues segment orders its list.
public enum IssueSort: String, CaseIterable, Identifiable, Sendable {
    /// The most recently updated first (default).
    case updated
    /// Most discussed first, then most recently updated.
    case comments

    public var id: Self { self }

    public static let key = "issueSort"
}

extension IssueLists {
    /// The list in `sort`'s order, total unchanged.
    public func sorted(_ sort: IssueSort) -> IssueLists {
        var sorted = self
        sorted.items = Self.order(items, sort)
        return sorted
    }

    private static func order(_ issues: [GitHubSearchIssue], _ sort: IssueSort) -> [GitHubSearchIssue] {
        let indexed = Array(issues.enumerated())
        return indexed.sorted { a, b in
            if sort == .comments, a.element.commentCount != b.element.commentCount {
                return a.element.commentCount > b.element.commentCount
            }
            switch (a.element.updatedAt, b.element.updatedAt) {
            case let (first?, second?) where first != second: return first > second
            case (_?, nil): return true
            case (nil, _?): return false
            default: return a.offset < b.offset
            }
        }
        .map(\.element)
    }
}
