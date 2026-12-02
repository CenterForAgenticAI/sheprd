import Foundation
import SheprdRemoteCore

/// What reading the issue lists came to.
public enum IssueListRead: Hashable, Sendable {
    case found(IssueLists)
    /// No github.com token: the phone is signed out and no paired computer
    /// lends an account.
    case noAccount
    /// A token was there, but GitHub could not be read with it.
    case failed
}

extension PullRequestReader {
    /// Recent, assigned, and created issues in `states`, with the phone's own
    /// sign-in first, then a lent token. `repositories` names `owner/repo`
    /// repositories checked out on paired computers so open issues there are
    /// included most recent first.
    public func issueLists(
        source: Lenders,
        states: Set<IssueFilter.State> = IssueFilter.openStates,
        repositories: [String] = []
    ) async -> IssueListRead {
        let host = Self.listHost
        guard await hasAccount(for: host, source: source) else { return .noAccount }
        let found = await attempt(host: host, source: source) { api, token in
            try await api.searchIssues(host: host, token: token, states: states, repositories: repositories)
        }
        return found.map(IssueListRead.found) ?? .failed
    }

    /// `target`'s issue detail, straight from GitHub; nil when no token reads it.
    public func issueDetail(_ target: IssueTarget, source: Lenders) async -> IssueReading? {
        await attemptWithLogin(host: target.host, source: source) { api, token, login in
            let detail = try await api.issueDetail(
                host: target.host, owner: target.owner, repo: target.repo, number: target.number, token: token
            )
            return IssueReading(detail: detail, viewerLogin: login.isEmpty ? nil : login)
        }
    }
}
