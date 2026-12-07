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
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        follower.pause()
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
        let chats = model.fleet.chatItems.filter { listed($0.computer, $0.workspace) }
        let terminals = model.fleet.terminalItems.filter { listed($0.computer, $0.workspace) }
        let agents = terminals.filter { $0.agent != nil }
        let shells = terminals.filter { $0.agent == nil }
        let now = Date.now

        var nextSections: [SectionModel] = []
        var nextItems: [String: SidebarItem] = [:]
        var nextUnseparated: Set<String> = []

        for section in HomeRow.sections(sort, chats: chats, agents: agents) {
            var ids: [String] = []
            for row in section.items {
                let pr: Home.PullRequest? = switch row {
                case let .chat(item): GitHubDirect.shared.badge(for: item.workspace)
                case let .agent(item): GitHubDirect.shared.badge(for: item.workspace)
                }
                let content = HomeRowContent.make(row, grouped: sort == .workspace, pullRequest: pr, now: now)
                ids.append(content.id)
                nextItems[content.id] = .agent(content)
            }
            if let last = ids.last { nextUnseparated.insert(last) }
            nextSections.append(SectionModel(id: "\(sort.rawValue)/\(section.id)", title: section.title, rows: ids))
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
        sections = nextSections
        itemsByID = nextItems
        unseparated = nextUnseparated

        guard let dataSource else { return }
        if rearranged || dataSource.snapshot().numberOfSections == 0 {
            var snapshot = NSDiffableDataSourceSnapshot<String, String>()
            for sec in sections {
                snapshot.appendSections([sec.id])
                snapshot.appendItems(sec.rows, toSection: sec.id)
            }
            let present = Set(snapshot.itemIdentifiers)
            snapshot.reconfigureItems(changedIDs.filter(present.contains))
            dataSource.apply(snapshot, animatingDifferences: table.window != nil && !UIAccessibility.isReduceMotionEnabled)
        } else if !changedIDs.isEmpty {
            var snapshot = dataSource.snapshot()
            snapshot.reconfigureItems(changedIDs)
            dataSource.apply(snapshot, animatingDifferences: false)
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
            (cell as? HomeRowCell)?.show(content, style: style, last: unseparated.contains(id), now: .now)
            return cell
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
        guard let id = dataSource?.itemIdentifier(for: indexPath), let item = itemsByID[id] else { return 44 }
        switch item {
        case let .agent(content):
            let margins = table.layoutMargins
            let w = max(table.bounds.width - margins.left - margins.right, 260)
            return content.layout(style, width: w, leading: RowGeometry.inset, trailing: RowGeometry.inset).height
        case .shell:
            return 44
        }
    }

    func tableView(_ tableView: UITableView, estimatedHeightForRowAt indexPath: IndexPath) -> CGFloat {
        self.tableView(tableView, heightForRowAt: indexPath)
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        guard let id = dataSource?.itemIdentifier(for: indexPath), let route = itemsByID[id]?.route else { return }
        actions.select(route)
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
