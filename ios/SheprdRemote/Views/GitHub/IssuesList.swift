import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Recent GitHub issues across checked-out repositories and the account, most
/// recent first, with filters for Assigned to Me, Created by Me, state, and
/// repository, plus swipe and context-menu shortcuts to create a worktree.
struct IssuesList: View {
    @Environment(AppModel.self) private var model
    var section: Binding<GitHubTabSection>?
    @State private var opened: WorkspaceKey?
    @State private var openedIssue: IssueRoute?
    @State private var creatingWorktreeFor: GitHubSearchIssue?
    @State private var query = ""
    @AppStorage(IssueSort.key) private var sort = IssueSort.updated
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()
    @State private var headerJump = HeaderJump()

    private var direct: GitHubDirect { GitHubDirect.shared }

    private static let indexedFrom = 12
    private static let headerKey = "issues/list"

    private var shown: IssueLists? {
        direct.issueLists.lists?.filtered(filter).matching(query).sorted(sort)
    }

    private var sectionTitle: String {
        switch filter.scope {
        case .all: "Recent"
        case .assigned: "Assigned to me"
        case .created: "Created by me"
        }
    }

    var body: some View {
        ScrollViewReader { proxy in
            list
                .overlay(alignment: .trailing) {
                    if let shown, shown.items.count >= Self.indexedFrom {
                        EdgeIndexStrip(parts: indexParts(shown)) { jump(to: $0, in: shown, proxy: proxy) }
                            .padding(.vertical, 24)
                            .padding(.trailing, 2)
                    }
                }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Title, repository, author, label")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) { IssueSortMenu(sort: $sort) }
            if let section {
                ToolbarItem(placement: .principal) { GitHubSectionPicker(selection: section) }
                ToolbarItem(placement: .topBarTrailing) {
                    IssueFilterMenu()
                }
            } else {
                ToolbarItem(placement: .topBarLeading) {
                    IssueFilterMenu()
                }
            }
        }
        .gitHubIssueRefresh()
        .navigationDestination(for: IssueRoute.self) { route in
            IssueDetailScreen(route: route, listed: direct.listedIssue(route))
                .makesRoomForConnectionToast()
        }
        .navigationDestination(item: $openedIssue) { route in
            IssueDetailScreen(route: route, listed: direct.listedIssue(route))
                .makesRoomForConnectionToast()
        }
        #if DEBUG
        .task {
            // `-gitHubDemoRefreshes YES` sets the same lists again every
            // 0.3 s, as a quiet refresh may, to check an open filter menu
            // keeps its place (`IssueFilterMenuScrollTests`).
            guard UserDefaults.standard.bool(forKey: "gitHubDemoRefreshes") else { return }
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(300))
                direct.showSampleIssues(GitHubSample.issueLists)
            }
        }
        .task {
            let demo = UserDefaults.standard.string(forKey: "githubDemoIssue")
            guard let demo, let first = GitHubSample.issueLists.items.first else { return }
            if demo == "detail" {
                openedIssue = IssueRoute(first)
            } else if demo == "worktree" {
                creatingWorktreeFor = first
            }
        }
        #endif
        .navigationDestination(item: $opened) { WorkspaceScreen(key: $0).makesRoomForConnectionToast() }
        .sheet(item: $creatingWorktreeFor) { issue in
            IssueWorktreeSheet(
                worktrees: IssueWorktrees(issue),
                computers: computers,
                title: issue.title,
                issueURL: issue.url,
                startsInForm: true
            ) { opened = $0 }
            .presentationDetents([.large])
        }
    }

    private var list: some View {
        List {
            if let lists = shown {
                if case .failed = direct.issueLists {
                    Section {
                        Label("GitHub could not be read. These may be out of date.", systemImage: "exclamationmark.triangle")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                }
                if !lists.items.isEmpty {
                    Section {
                        ForEach(lists.items) { issue in
                            row(issue).id(rowID(issue))
                        }
                    } header: {
                        header(sectionTitle, shown: lists.items.count, total: lists.total)
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .listSectionSpacing(14)
        .refreshable {
            await direct.refreshIssueLists(
                source: model.fleet.gitHubLenders,
                states: filter.states,
                repositories: model.fleet.gitHubRepositories,
                contributedOnly: filter.contributedOnly
            )
        }
        .overlay { empty }
    }

    private func rowID(_ issue: GitHubSearchIssue) -> String { "issues/\(issue.id)" }

    private func indexParts(_ lists: IssueLists) -> [EdgeIndex.Part] {
        guard !lists.items.isEmpty else { return [] }
        return [
            EdgeIndex.Part(
                target: Self.headerKey,
                title: sectionTitle,
                rows: lists.items.map { (rowID($0), $0.dot) }
            ),
        ]
    }

    private func jump(to target: String, in lists: IssueLists, proxy: ScrollViewProxy) {
        let header = lists.items.first.map(rowID) == target ? Self.headerKey : nil
        headerJump.go(to: header ?? target, proxy: proxy)
    }

    private func header(_ title: String, shown: Int, total: Int) -> some View {
        HStack {
            Text(title)
            Spacer()
            if total > shown { Text("\(shown) of \(total)").textCase(nil) }
        }
        .background(RefreshSpinner(active: direct.loadingIssueLists))
        .id(Self.headerKey)
        .background(HeaderMark(jump: headerJump, key: Self.headerKey))
    }

    private func row(_ issue: GitHubSearchIssue) -> some View {
        let worktrees = IssueWorktrees(issue)
        let places = worktrees.workspacePlaces(in: computers)
        let repoComputers = worktrees.repoComputers(in: computers)
        return NavigationLink(value: IssueRoute(issue)) {
            IssueListRow(issue: issue, places: places, repoComputers: repoComputers)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button {
                creatingWorktreeFor = issue
            } label: {
                Label("Worktree", systemImage: "arrow.triangle.branch")
            }
            .tint(.blue)
        }
        .contextMenu {
            Button("Create Worktree", systemImage: "arrow.triangle.branch") {
                creatingWorktreeFor = issue
            }
            ForEach(places, id: \.self) { place in
                Button("Open Workspace on \(place.computer)", systemImage: "laptopcomputer") {
                    opened = WorkspaceKey(device: place.device, workspace: place.workspace)
                }
            }
            if let url = issue.url {
                Link(destination: url) { Label("Open on GitHub", systemImage: "safari") }
                ShareLink(item: url)
            }
        }
    }

    private var computers: [ComputerWorkspaces] {
        #if DEBUG
        if GitHubSample.enabled { return GitHubSample.computers }
        #endif
        return model.fleet.computerWorkspaces
    }

    @ViewBuilder private var empty: some View {
        if let lists = direct.issueLists.lists, lists.filtered(filter).isEmpty, lists.states != filter.states, direct.loadingIssueLists {
            LoadingIssues()
        } else if let lists = direct.issueLists.lists, lists.filtered(filter).isEmpty, !lists.isEmpty || !filter.isStandard {
            unmatched
        } else if let lists = direct.issueLists.lists?.filtered(filter), !lists.isEmpty, lists.matching(query).isEmpty {
            ContentUnavailableView.search(text: query)
        } else if direct.loadingIssueLists, direct.issueLists.lists == nil {
            LoadingIssues()
        } else {
            unloaded
        }
    }

    private var unmatched: some View {
        ContentUnavailableView {
            Label("No issues", systemImage: "line.3.horizontal.decrease.circle")
        } description: {
            Text("None match the filter.")
        } actions: {
            Button("Show Open Issues") { withAnimation(.snappy) { filter = IssueFilter() } }
                .buttonStyle(.bordered)
        }
    }

    @ViewBuilder private var unloaded: some View {
        switch direct.issueLists {
        case .noAccount:
            ContentUnavailableView {
                Label("No GitHub account", systemImage: "smallcircle.filled.circle")
            } description: {
                Text("Sign in to GitHub on this \(UIDevice.current.model), or let a paired computer lend its sign-in.")
            } actions: {
                NavigationLink("Open Settings › GitHub") { GitHubSettingsView().makesRoomForConnectionToast() }
                    .buttonStyle(.borderedProminent)
            }
        case .unread:
            LoadingIssues()
        case let .read(lists) where lists.isEmpty:
            ContentUnavailableView("No open issues", systemImage: "smallcircle.filled.circle",
                                   description: Text("Recent open issues across your repositories, and issues you created or are assigned to, appear here."))
        case .failed(nil):
            ContentUnavailableView("GitHub could not be read", systemImage: "exclamationmark.triangle",
                                   description: Text("Pull down to try again."))
        case .read, .failed:
            EmptyView()
        }
    }
}

private struct IssueSortMenu: View {
    @Binding var sort: IssueSort

    var body: some View {
        Menu {
            Picker("Sort Issues", selection: $sort.animation()) {
                ForEach(IssueSort.allCases) { sort in
                    switch sort {
                    case .updated: Label("Recently Updated", systemImage: "clock").tag(sort)
                    case .comments: Label("Most Discussed", systemImage: "bubble.left.and.bubble.right").tag(sort)
                    }
                }
            }
        } label: {
            Image(systemName: "arrow.up.arrow.down")
        }
        .accessibilityLabel("Sort issues")
    }
}

private struct LoadingIssues: View {
    var body: some View {
        HStack(spacing: 8) {
            ProgressView()
            Text("Loading issues…").foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
    }
}

/// An issue's row: repository and number, title, labels & comment count, and
/// whether a paired computer already has a worktree or checkout of its repo.
private struct IssueListRow: View {
    var issue: GitHubSearchIssue
    var places: [WorkspacePlace]
    var repoComputers: [String]

    var body: some View {
        let look = IssueLook(issue.state, reason: issue.stateReason)
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                Image(systemName: look.symbol).font(.caption.weight(.semibold)).foregroundStyle(look.color)
                Text(verbatim: "\(issue.repository) #\(issue.number)").font(.caption.monospaced())
                    .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 4)
                Text(verbatim: PullRequestLink.age(issue.updatedAt)).font(.caption).foregroundStyle(.secondary)
            }
            Text(verbatim: issue.title).lineLimit(2)
            if !issue.labels.isEmpty || issue.commentCount > 0 {
                HStack(spacing: 6) {
                    ForEach(issue.labels.prefix(3)) { label in
                        IssueLabelPill(label: label)
                    }
                    Spacer(minLength: 4)
                    if issue.commentCount > 0 {
                        IconText("\(issue.commentCount)", systemImage: "bubble.left")
                            .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                    }
                }
            }
            whereLine
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }

    private var whereLine: some View {
        Group {
            if let first = places.first {
                let others = Set(places.map(\.device)).subtracting([first.device]).count
                IconText(others == 0 ? "Worktree on \(first.computer)" : "Worktree on \(first.computer) and \(others) more",
                         systemImage: "laptopcomputer")
                    .foregroundStyle(.secondary)
            } else if !repoComputers.isEmpty {
                let names = repoComputers.prefix(2).joined(separator: ", ")
                let suffix = repoComputers.count > 2 ? " +\(repoComputers.count - 2)" : ""
                IconText("Repo on \(names)\(suffix)", systemImage: "arrow.triangle.branch")
                    .foregroundStyle(Color.accentColor)
            } else {
                IconText("No checkout on any computer", systemImage: "icloud")
                    .foregroundStyle(.tertiary)
            }
        }
        .font(.caption2)
        .lineLimit(1)
    }
}

private extension GitHubSearchIssue {
    var dot: Home.AgentStatus {
        state == .open ? .idle : .done
    }
}
