import Foundation
import SheprdGitHub

/// An issue a list opens, as a navigation value: where it lives, its number,
/// and enough metadata to render its header immediately while detail loads.
struct IssueRoute: Hashable, Identifiable {
    let host: GitHubHost
    let owner: String
    let repo: String
    let number: UInt64
    let url: URL?

    var id: String { "\(host.name)/\(owner)/\(repo)#\(number)".lowercased() }

    init(host: GitHubHost, owner: String, repo: String, number: UInt64, url: URL?) {
        self.host = host
        self.owner = owner
        self.repo = repo
        self.number = number
        self.url = url
    }

    init(_ issue: GitHubSearchIssue) {
        self.init(host: issue.host, owner: issue.owner, repo: issue.repo, number: issue.number, url: issue.url)
    }

    var target: IssueTarget {
        IssueTarget(host: host, owner: owner, repo: repo, number: number)
    }
}

extension GitHubSearchIssue {
    func names(_ route: IssueRoute) -> Bool {
        host == route.host && number == route.number
            && owner.caseInsensitiveCompare(route.owner) == .orderedSame
            && repo.caseInsensitiveCompare(route.repo) == .orderedSame
    }
}
