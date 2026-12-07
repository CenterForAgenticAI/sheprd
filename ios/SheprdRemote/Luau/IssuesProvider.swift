import Foundation
import MoonKit
import Observation
import SheprdGitHub
import SheprdRemoteCore
import UIKit

/// The GitHub tab's Issues model as Luau reads it: `app.issues`, filtered,
/// searched, and sorted (most recent first by default) by the same Swift
/// logic as `IssuesList`.
///
/// Requests: `{ query = text }`, `{ sort = "updated" | "comments" }`,
/// `{ refresh = true }`, `{ resetFilter = true }`, `{ github = true }`,
/// `{ worktree = id }`, `{ device = id, workspace = id }`, and `{ web = id }`.
@MainActor
final class IssuesProvider: Provider, MoonListProvider {
    let name = "issues"

    var openWorkspace: (WorkspaceKey) -> Void = { _ in }
    var openWorktree: (GitHubSearchIssue) -> Void = { _ in }
    var openPage: (URL) -> Void = { _ in }
    var openGitHubSettings: () -> Void = {}
    var resetFilter: () -> Void = {}
    var isScrolling: () -> Bool = { false }

    private let model: AppModel
    private var link: ProviderLink?
    private var query = ""
    private var refreshing = false
    private var paused = false
    private var stale = false
    private var queued = false
    private var last = IssuesSnapshot()
    private var hasPublished = false

    private var direct: GitHubDirect { GitHubDirect.shared }

    init(model: AppModel) {
        self.model = model
    }

    func start(_ link: ProviderLink) {
        self.link = link
        follow()
    }

    func pause() {
        paused = true
        queued = false
        stale = false
    }

    func resume() {
        let wasPaused = paused
        paused = false
        if wasPaused || !hasPublished {
            follow()
        }
    }

    func settleIfNeeded() {
        guard stale, !paused, !isScrolling() else { return }
        stale = false
        follow()
    }

    func receive(_ message: LuauValue, from mod: String?) {
        if let text = message["query"]?.string {
            query = text
        } else if let sort = message["sort"]?.string.flatMap(IssueSort.init(rawValue:)) {
            UserDefaults.standard.set(sort.rawValue, forKey: IssueSort.key)
        } else if message["refresh"] != nil {
            refresh()
        } else if message["resetFilter"] != nil {
            UserDefaults.standard.set(IssueFilter().rawValue, forKey: IssueFilter.key)
            resetFilter()
        } else if message["github"] != nil {
            openGitHubSettings()
        } else if let id = message["worktree"]?.string, let issue = last.issues[id] {
            openWorktree(issue)
        } else if let device = message["device"]?.string, let workspace = message["workspace"]?.string,
                  !device.isEmpty, !workspace.isEmpty {
            openWorkspace(WorkspaceKey(device: device, workspace: workspace))
        } else if let id = message["web"]?.string, let url = last.issues[id]?.url {
            openPage(url)
        }
        publish()
    }

    func route(for id: String) -> IssueRoute? {
        last.issues[id].map(IssueRoute.init)
    }

    func issue(for id: String) -> GitHubSearchIssue? {
        last.issues[id]
    }

    func republish() {
        publish()
    }

    private func follow() {
        guard !paused else { return }
        queued = false
        stale = false
        withObservationTracking { publish() } onChange: { [weak self] in
            Task { @MainActor in self?.modelChanged() }
        }
    }

    private func modelChanged() {
        guard !paused else { return }
        if isScrolling() {
            if !stale {
                stale = true
                settleSoon()
            }
            return
        }
        guard !queued else { return }
        queued = true
        Task { @MainActor [weak self] in
            guard let self, self.queued, !self.paused else { return }
            self.follow()
        }
    }

    private func settleSoon() {
        Task { @MainActor [weak self] in
            while let self, self.stale, !self.paused {
                try? await Task.sleep(for: .milliseconds(160))
                guard !self.paused else { return }
                if !self.isScrolling() {
                    self.settleIfNeeded()
                    return
                }
            }
        }
    }

    private func refresh() {
        guard !refreshing else { return }
        refreshing = true
        Task {
            await direct.refreshIssueLists(
                source: model.fleet.gitHubLenders,
                states: filter.states,
                repositories: model.fleet.gitHubRepositories,
                contributedOnly: filter.contributedOnly
            )
            refreshing = false
            publish()
        }
    }

    private var filter: IssueFilter {
        UserDefaults.standard.string(forKey: IssueFilter.key).flatMap(IssueFilter.init(rawValue:)) ?? IssueFilter()
    }

    private var sort: IssueSort {
        UserDefaults.standard.string(forKey: IssueSort.key).flatMap(IssueSort.init(rawValue:)) ?? .updated
    }

    private var computers: [ComputerWorkspaces] {
        #if DEBUG
        if GitHubSample.enabled { return GitHubSample.computers }
        #endif
        return model.fleet.computerWorkspaces
    }

    private func publish() {
        guard let link else { return }
        let next = IssuesSnapshot(
            lists: direct.issueLists,
            loading: direct.loadingIssueLists,
            refreshing: refreshing,
            query: query,
            sort: sort,
            filter: filter,
            device: UIDevice.current.model,
            computers: computers
        )
        if hasPublished, next.value == last.value { return }
        last = next
        hasPublished = true
        link.publish(last.value)
    }
}

/// One publication of `app.issues`: the list filtered, searched, and sorted,
/// and the issues its rows name by id.
struct IssuesSnapshot {
    private(set) var value = LuauValue.emptyTable
    private(set) var issues: [String: GitHubSearchIssue] = [:]

    init() {}

    init(
        lists: GitHubDirect.IssueListsState,
        loading: Bool,
        refreshing: Bool,
        query: String,
        sort: IssueSort,
        filter: IssueFilter = IssueFilter(),
        device: String,
        computers: [ComputerWorkspaces],
        now: Date = .now
    ) {
        let filtered = lists.lists?.filtered(filter)
        let shown = filtered?.matching(query).sorted(sort)
        let items = shown?.items ?? []
        var rows: [String: LuauValue] = [:]
        for issue in items where issues[issue.id] == nil {
            let worktrees = IssueWorktrees(issue)
            let places = worktrees.workspacePlaces(in: computers)
            let repoComputers = worktrees.repoComputers(in: computers)
            issues[issue.id] = issue
            rows[issue.id] = Self.row(issue, places: places, repoComputers: repoComputers, now: now)
        }
        let sectionTitle: String = switch filter.scope {
        case .all: "Recent"
        case .assigned: "Assigned to me"
        case .created: "Created by me"
        }
        value = .fields([
            "status": .string(Self.status(lists)),
            "loading": .bool(loading),
            "refreshing": .bool(refreshing),
            "query": .string(query),
            "sort": .string(sort.rawValue),
            "filtered": .bool(!filter.isStandard),
            "sectionTitle": .string(sectionTitle),
            "device": .string(device),
            "any": .bool(!(lists.lists?.isEmpty ?? true)),
            "items": .table(array: items.map { .string($0.id) }, fields: [:]),
            "total": .number(Double(shown?.total ?? 0)),
            "rows": .fields(rows),
        ])
    }

    private static func status(_ lists: GitHubDirect.IssueListsState) -> String {
        switch lists {
        case .unread: "unread"
        case .noAccount: "noAccount"
        case .failed: "failed"
        case .read: "read"
        }
    }

    private static func row(
        _ issue: GitHubSearchIssue,
        places: [WorkspacePlace],
        repoComputers: [String],
        now: Date
    ) -> LuauValue {
        var fields: [String: LuauValue] = [
            "id": .string(issue.id),
            "repository": .string("\(issue.repository) #\(issue.number)"),
            "title": .string(issue.title),
            "age": .string(PullRequestLink.age(issue.updatedAt, now: now)),
            "state": .string(state(issue)),
            "comments": .number(Double(issue.commentCount)),
            "labels": .table(array: issue.labels.map {
                var labelFields: [String: LuauValue] = ["name": .string($0.name)]
                if let color = $0.color { labelFields["color"] = .string(color) }
                return .fields(labelFields)
            }, fields: [:]),
            "places": .table(array: places.map {
                .fields(["computer": .string($0.computer), "device": .string($0.device), "workspace": .string($0.workspace)])
            }, fields: [:]),
            "computers": .number(Double(Set(places.map(\.device)).count)),
            "repoComputers": .table(array: repoComputers.map { .string($0) }, fields: [:]),
        ]
        if let author = issue.author { fields["author"] = .string(author) }
        if let url = issue.url { fields["url"] = .string(url.absoluteString) }
        return .fields(fields)
    }

    private static func state(_ issue: GitHubSearchIssue) -> String {
        switch issue.state {
        case .open: "open"
        case .closed:
            switch issue.stateReason {
            case .notPlanned, .duplicate: "closedNotPlanned"
            default: "closedCompleted"
            }
        case .unknown: "unknown"
        }
    }
}
