import Observation
import SheprdRemoteCore
import SwiftUI
import UIKit

private final class TitledSidebarDataSource: UITableViewDiffableDataSource<String, String> {
    var titleForSection: (Int) -> String? = { _ in nil }

    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        titleForSection(section)
    }
}

/// UIKit table controller for the iPad sidebar's `AttentionList`: reuses
/// `HomeRowCell`, `HomeRowContent`, `HomeRowStyle`, and `ModelFollower` so
/// iPad scrolling matches iPhone Home's speed.
@MainActor
final class IPadSidebarController: UIViewController, UITableViewDelegate {
    struct Actions {
        var select: (Route) -> Void = { _ in }
        var openWindow: (Route) -> Void = { _ in }
        var refresh: () -> Void = {}
    }

    private enum SidebarItem {
        case agent(HomeRowContent)
        case shell(title: String, route: Route)

        var route: Route? {
            switch self {
            case let .agent(content): content.route
            case let .shell(_, route): route
            }
        }
    }

    private struct SectionModel: Equatable {
        let id: String
        let title: String
        let rows: [String]
    }

    var actions = Actions()
    let model: AppModel
    let table = UITableView(frame: .zero, style: .insetGrouped)
    private let follower = ModelFollower()
    private var dataSource: TitledSidebarDataSource?
    private var sort = AgentSort.priority
    private var selection: Route?
    private var currentStyle: HomeRowStyle?
    private var sections: [SectionModel] = []
    private var itemsByID: [String: SidebarItem] = [:]
    private var unseparated: Set<String> = []
    /// Callers whose folded workers are all shown.
    private var expanded = Set<String>()
    /// The rows under a caller, which slide out from under it.
    private var workerIDs = Set<String>()
    /// Workers just started, whose lines draw themselves in as they show.
    private var arriving = Set<String>()
    private var ticker: Timer?

    private static let shellCellID = "SidebarShell"

    init(model: AppModel) {
        self.model = model
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func loadView() {
        let root = UIView()
        root.addSubview(table)
        view = root
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        table.delegate = self
        table.separatorStyle = .none
        table.keyboardDismissMode = .onDrag
        table.register(HomeRowCell.self, forCellReuseIdentifier: HomeRowCell.reuseID)
        table.register(UITableViewCell.self, forCellReuseIdentifier: Self.shellCellID)

        let refreshControl = UIRefreshControl()
        refreshControl.addTarget(self, action: #selector(pulledRefresh(_:)), for: .valueChanged)
        table.refreshControl = refreshControl

        let source = TitledSidebarDataSource(tableView: table) { [unowned self] table, indexPath, id in
            makeCell(table, indexPath, id)
        }
        source.titleForSection = { [weak self] section in
            guard let self, sections.indices.contains(section) else { return nil }
            return sections[section].title
        }
        source.defaultRowAnimation = .fade
        dataSource = source

        follower.follow(table)
        follower.read = { [weak self] in self?.readModel() }

        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitUserInterfaceStyle.self, UITraitDisplayScale.self,
        ]) { (controller: IPadSidebarController, _) in
            controller.currentStyle = nil
            controller.reloadAll()
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(differentiateWithoutColorChanged),
            name: UIAccessibility.differentiateWithoutColorDidChangeNotification, object: nil
        )
    }

    @objc private func differentiateWithoutColorChanged() {
        currentStyle = nil
        reloadAll()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        table.frame = view.bounds
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        claimBars(for: table)
        follower.resume()
        guard self.ticker == nil else { return }
        // Moves the status lines' times on, also while the list scrolls.
        let ticker = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        ticker.tolerance = 0.1
        RunLoop.main.add(ticker, forMode: .common)
        self.ticker = ticker
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        follower.pause()
        ticker?.invalidate()
        ticker = nil
    }

    private func tick() {
        let now = Date.now
        for case let cell as HomeRowCell in table.visibleCells { cell.tick(now) }
    }

    override func didMove(toParent parent: UIViewController?) {
        super.didMove(toParent: parent)
        claimBars(for: table)
    }

    func configure(sort: AgentSort, selection: Route?) {
        let sortChanged = self.sort != sort
        let selChanged = self.selection != selection
        self.sort = sort
        self.selection = selection
        if sortChanged {
            follower.changed()
        } else if selChanged {
            syncSelection()
        }
    }

    private var style: HomeRowStyle {
        if let currentStyle { return currentStyle }
        let s = HomeRowStyle(
            traits: table.traitCollection,
            titleLines: RowLines.titleDefault,
            detailLines: RowLines.detailDefault
        )
        currentStyle = s
        return s
    }

    private func readModel() {
        guard isViewLoaded else { return }
        let listed = model.agentListFilter()
        let chats = model.fleet.chatItems.filter { listed($0.computer, $0.workspace, $0.chat.labels) }.nested()
        let includeShells = model.agentScopeStore.label == nil
        let terminals = model.fleet.terminalItems.filter {
            (includeShells || $0.agent != nil) && listed($0.computer, $0.workspace, $0.agent?.labels)
        }
        let agents = terminals.filter { $0.agent != nil }
        let shells = terminals.filter { $0.agent == nil }
        let offline = model.fleet.signals.offlineDevices
        let now = Date.now

        var nextSections: [SectionModel] = []
        var nextItems: [String: SidebarItem] = [:]
        var nextUnseparated: Set<String> = []
        var nextWorkers = Set<String>()

        for section in HomeRow.sections(sort, chats: chats, agents: agents) {
            var ids: [String] = []
            for row in section.items {
                let pr: Home.PullRequest? = switch row {
                case let .chat(item): GitHubDirect.shared.badge(for: item.workspace)
                case let .agent(item): GitHubDirect.shared.badge(for: item.workspace)
                }
                let content = HomeRowContent.make(
                    row, grouped: sort == .workspace && !row.favorite, pullRequest: pr, now: now, offline: offline.contains(row.device)
                )
                ids.append(content.id)
                nextItems[content.id] = .agent(content)
                guard case let .chat(item) = row else { continue }
                let workers = HomeRowContent.workers(
                    of: item, expanded: expanded.contains(row.id), pullRequest: GitHubDirect.shared.badge(for:), now: now, offline: offline.contains(row.device)
                )
                // Joined to their caller, so nothing parts them.
                if let first = workers.first, first.face.nested != nil { nextUnseparated.insert(content.id) }
                for worker in workers {
                    ids.append(worker.id)
                    nextWorkers.insert(worker.id)
                    nextItems[worker.id] = .agent(worker)
                    if worker.face.nested?.continues == true { nextUnseparated.insert(worker.id) }
                }
            }
            if let last = ids.last { nextUnseparated.insert(last) }
            let title = section.recentCounts.map { "\(section.title)  \($0)" } ?? section.title
            nextSections.append(SectionModel(id: "\(sort.rawValue)/\(section.id)", title: title, rows: ids))
        }

        if !shells.isEmpty {
            var ids: [String] = []
            for item in shells {
                if let pane = item.terminal.firstPane {
                    let route = Route.term(PaneKey(device: item.computer.device, pane: pane.pane), title: item.terminal.label)
                    let id = "shell/\(item.id)"
                    ids.append(id)
                    nextItems[id] = .shell(title: "\(item.terminal.label) · \(item.workspace.label)", route: route)
                }
            }
            if !ids.isEmpty {
                if let last = ids.last { nextUnseparated.insert(last) }
                nextSections.append(SectionModel(id: "terminals", title: "Terminals", rows: ids))
            }
        }

        let oldItems = itemsByID
        var changedIDs: [String] = []
        for (id, item) in nextItems {
            if let prev = oldItems[id] {
                switch (prev, item) {
                case let (.agent(a), .agent(b)) where !a.looks(like: b):
                    changedIDs.append(id)
                case let (.shell(t1, r1), .shell(t2, r2)) where t1 != t2 || r1 != r2:
                    changedIDs.append(id)
                default:
                    break
                }
            }
        }

        let rearranged = nextSections != sections
        let oldTitles = rearranged ? Dictionary(uniqueKeysWithValues: sections.map { ($0.id, $0.title) }) : [:]
        let animates = table.window != nil && !UIAccessibility.isReduceMotionEnabled
        if rearranged {
            let before = Set(oldItems.keys), after = Set(nextItems.keys)
            let started = after.subtracting(before), ended = before.subtracting(after)
            let onlyWorkers = started.isSubset(of: nextWorkers) && ended.isSubset(of: workerIDs)
            dataSource?.defaultRowAnimation = onlyWorkers ? .top : .fade
            arriving = animates && !before.isEmpty ? started.intersection(nextWorkers) : []
        }
        sections = nextSections
        itemsByID = nextItems
        workerIDs = nextWorkers
        unseparated = nextUnseparated

        guard let dataSource else { return }
        if rearranged || dataSource.snapshot().numberOfSections == 0 {
            var snapshot = NSDiffableDataSourceSnapshot<String, String>()
            for sec in sections {
                snapshot.appendSections([sec.id])
                snapshot.appendItems(sec.rows, toSection: sec.id)
                if let oldTitle = oldTitles[sec.id], oldTitle != sec.title {
                    snapshot.reloadSections([sec.id])
                }
            }
            let present = Set(snapshot.itemIdentifiers)
            snapshot.reconfigureItems(changedIDs.filter(present.contains))
            dataSource.apply(snapshot, animatingDifferences: animates)
        } else if !changedIDs.isEmpty {
            var snapshot = dataSource.snapshot()
            snapshot.reconfigureItems(changedIDs)
            dataSource.apply(snapshot, animatingDifferences: false)
            // Rows asked their heights again: a button may have come or gone.
            if changedIDs.contains(where: { height(oldItems[$0]) != height(nextItems[$0]) }) { table.performBatchUpdates(nil) }
        }
        syncSelection()
    }

    private func syncSelection() {
        guard let dataSource else { return }
        guard let selection else {
            if let selected = table.indexPathForSelectedRow { table.deselectRow(at: selected, animated: false) }
            return
        }
        if let match = itemsByID.first(where: { $0.value.route == selection })?.key,
           let ip = dataSource.indexPath(for: match),
           table.indexPathForSelectedRow != ip {
            table.selectRow(at: ip, animated: false, scrollPosition: .none)
        }
    }

    private func reloadAll() {
        guard let dataSource else { return }
        var snapshot = dataSource.snapshot()
        snapshot.reloadItems(snapshot.itemIdentifiers)
        dataSource.applySnapshotUsingReloadData(snapshot)
    }

    private func makeCell(_ table: UITableView, _ indexPath: IndexPath, _ id: String) -> UITableViewCell {
        guard let item = itemsByID[id] else {
            return table.dequeueReusableCell(withIdentifier: Self.shellCellID, for: indexPath)
        }
        switch item {
        case let .agent(content):
            let cell = table.dequeueReusableCell(withIdentifier: HomeRowCell.reuseID, for: indexPath)
            guard let row = cell as? HomeRowCell else { return cell }
            row.act = { [weak self] in self?.act($0, on: content) }
            row.labels.filter = { [weak self] in self?.model.agentScopeStore.toggleLabel($0) }
            row.show(content, style: style, last: unseparated.contains(id), now: .now)
            return row
        case let .shell(title, _):
            let cell = table.dequeueReusableCell(withIdentifier: Self.shellCellID, for: indexPath)
            var config = cell.defaultContentConfiguration()
            config.text = title
            config.image = UIImage(systemName: "apple.terminal")
            config.textProperties.numberOfLines = 1
            cell.contentConfiguration = config
            return cell
        }
    }

    func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        height(dataSource?.itemIdentifier(for: indexPath).flatMap { itemsByID[$0] })
    }

    private func height(_ item: SidebarItem?) -> CGFloat {
        switch item {
        case let .agent(content):
            let margins = table.layoutMargins
            let w = max(table.bounds.width - margins.left - margins.right, 260)
            return content.layout(style, width: w, leading: RowGeometry.inset, trailing: RowGeometry.inset).height
        case .shell, nil:
            return 44
        }
    }

    /// Does what a row's button offers: opens the chat to sign in, or starts
    /// its agent again.
    private func act(_ action: ChatStatusLine.Action, on content: HomeRowContent) {
        guard let route = content.route else { return }
        if action == .signIn {
            actions.select(route)
        } else if case let .chat(key, _) = route {
            Task { await model.restart(key, row: content.id, in: table) }
        }
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        self.tableView(tableView, heightForRowAt: indexPath)
    }

    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        if let row = cell as? HomeRowCell, let id = row.content?.id, arriving.remove(id) != nil { row.arrive() }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = itemsByID[id] else { return }
        if case let .agent(content) = item, let caller = content.folds {
            if expanded.remove(caller) == nil { expanded.insert(caller) }
            readModel()
        } else if let route = item.route {
            actions.select(route)
        }
    }

    func tableView(
        _ tableView: UITableView,
        contextMenuConfigurationForRowAt indexPath: IndexPath,
        point: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = itemsByID[id], let route = item.route else { return nil }
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [weak self] _ in
            guard let self else { return UIMenu() }
            var menuItems: [UIAction] = [
                UIAction(title: "Open in New Window", image: UIImage(systemName: "macwindow.badge.plus")) { _ in
                    self.actions.openWindow(route)
                },
            ]
            if case let .agent(content) = item {
                if let read = content.read {
                    menuItems.append(UIAction(
                        title: read.unread ? "Mark as Read" : "Mark as Unread",
                        image: UIImage(systemName: read.unread ? "envelope.open" : "envelope.badge")
                    ) { _ in
                        self.model.setRead(read.unread, [read.key])
                    })
                    menuItems.append(UIAction(title: String(localized: "Manage labels"), image: UIImage(systemName: "tag")) { _ in
                        self.manageLabels(read.key, model: self.model)
                    })
                }
                if let fav = content.favorite {
                    menuItems.append(UIAction(
                        title: fav.favorite ? "Remove from Favorites" : "Add to Favorites",
                        image: UIImage(systemName: fav.favorite ? "star.slash" : "star")
                    ) { _ in
                        self.model.toggleFavorite(fav)
                    })
                }
            }
            return UIMenu(children: menuItems)
        }
    }

    @objc private func pulledRefresh(_ control: UIRefreshControl) {
        actions.refresh()
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            control.endRefreshing()
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        follower.scrolled()
    }
}
