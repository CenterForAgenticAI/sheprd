import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI

/// What Home's list shows, as its toolbar and empty state need it. The
/// list sets each value only when it changes, so the views reading them
/// update only then (`HomeListController.refresh`).
@MainActor
@Observable
final class HomeSummary {
    /// The unread agents' panes, which the toolbar counts.
    private(set) var unread: [PaneKey] = []
    /// The sections' `ChatList.key`s, which Collapse All folds.
    private(set) var sectionKeys: [String] = []
    enum EmptyState: Equatable {
        case loading, unavailable, noChats, noUnread, noScopeMatches, onlineOnly
        case label(String)
    }
    private(set) var emptyState: EmptyState?
    /// Some computer is listed, so new work has somewhere to go.
    private(set) var hasMachines = false

    /// The list already applied inbox, label, scope and unread filters.
    /// Never infer its contents a second time from the raw workspaces.
    static func presentation(
        model: AppModel, visible: [Fleet.Machine], hasRows: Bool, unreadOnly: Bool
    ) -> EmptyState? {
        guard !hasRows, !visible.contains(where: { $0.status == .revoked }) else { return nil }
        // The pairing recovery or first-launch view owns an empty fleet.
        guard !model.fleet.machines.isEmpty else { return nil }
        let scope = model.agentScope
        func included(_ machine: Fleet.Machine) -> Bool {
            if case let .workspace(device, _) = scope { return machine.id == device }
            return true
        }
        let selected = visible.filter { included($0) }
        let filters = model.agentScopeStore
        if selected.isEmpty, filters.onlineOnly {
            let tagged = model.tagFilter.shown(among: model.shownComputers)
            let hidden = model.fleet.machines.filter { tagged.contains($0.id) && included($0) }
            guard !hidden.isEmpty else { return nil }
            return hidden.contains { $0.status == .connecting } ? .loading : .onlineOnly
        }
        guard let state = emptyState(for: selected) else { return nil }
        guard state == .noChats else { return state }
        if unreadOnly { return .noUnread }
        if let label = filters.label { return .label(label) }
        if scope != nil { return .noScopeMatches }
        return .noChats
    }

    /// Only a fresh report from every selected computer confirms an empty list.
    static func emptyState(for machines: [Fleet.Machine]) -> EmptyState? {
        guard !machines.isEmpty else { return nil }
        var state = EmptyState.noChats
        for machine in machines {
            switch machine.status {
            case .revoked: return nil
            case .connecting: state = .loading
            case .online:
                switch machine.homeState {
                case .waiting: state = .loading
                case .current where machine.hasCurrentHome: continue
                case .current, .unreachable, .refused:
                    if state != .loading { state = .unavailable }
                }
            case .offline, .outdated, .relayBanned:
                if state != .loading { state = .unavailable }
            }
        }
        return state
    }

    func update(unread: [PaneKey], sectionKeys: [String], emptyState: EmptyState?, hasMachines: Bool) {
        if self.unread != unread { self.unread = unread }
        if self.sectionKeys != sectionKeys { self.sectionKeys = sectionKeys }
        if self.emptyState != emptyState { self.emptyState = emptyState }
        if self.hasMachines != hasMachines { self.hasMachines = hasMachines }
    }
}

/// A section of Home's list as its header and its rows' order show it.
struct HomeListSection: Equatable {
    /// `ChatList.key`: what `CollapsedStore.home` keeps it folded by.
    var key: String
    var title: String
    var count: Int
    var recentCounts: String?
    var countLabel: String { recentCounts ?? count.formatted() }
    /// The status its rows share, shown as a colored dot.
    var status: Home.AgentStatus?
    /// The favorites' section, which shows a star instead.
    var starred = false
    var folded = false
    /// Its rows' ids, none while folded.
    var rows: [String]
}

/// What Home's list shows: the maintainer's announcement first, the cards
/// of computers that unpaired this phone, its sections, and each row's
/// content.
@MainActor
struct HomeListState {
    var announcement: Announcement.Message?
    var sections: [HomeListSection] = []
    var unpaired: [Computer] = []
    var contents: [String: HomeRowContent] = [:]
    /// The ids of the rows under a caller's (`HomeRowContent.workers`),
    /// which the edge index passes over.
    var workers = Set<String>()

    /// The id of the cards' section, which no sort's section has.
    static let unpairedSection = "unpaired"
    /// The announcement's section, above every other.
    static let announcementSection = "announcement"

    static func unpairedID(_ computer: Computer) -> String { "unpaired/\(computer.device)" }

    static func announcementID(_ message: Announcement.Message) -> String { "announcement/\(message.id)" }

    /// What changes when a row moves, appears, or goes, or a header
    /// changes, but not when a row's text does.
    struct Arrangement: Equatable {
        var announcement: Announcement.Message?
        var sections: [HomeListSection]
        var unpaired: [String]
    }

    var arrangement: Arrangement {
        Arrangement(announcement: announcement, sections: sections, unpaired: unpaired.map(Self.unpairedID))
    }

    /// The rows drawn without a separator under them: the last of each
    /// section, connected worker lines, and those followed by a question card.
    var unseparated: Set<String> {
        var ids = Set<String>()
        for section in sections {
            for (index, id) in section.rows.enumerated() {
                let next = index + 1 < section.rows.count ? section.rows[index + 1] : nil
                if (next.map { contents[$0]?.card != nil } ?? true) || contents[id]?.face.nested?.joinedBelow == true {
                    ids.insert(id)
                }
            }
        }
        return ids
    }
}

/// Makes Home's list state from its sections, keeping each row's content
/// while its agent, place, and pull request stay as they were, so an
/// update from a computer, several a second while agents work, rebuilds
/// only the rows it changed.
@MainActor
final class HomeListBuilder {
    private struct Entry {
        var row: HomeRow
        var grouped: Bool
        var pullRequest: Home.PullRequest?
        /// The minute it was made in: times such as "5m" age.
        var minute: Int
        var content: HomeRowContent
        var expanded: Bool
        var workers: [HomeRowContent]
    }

    /// The callers whose folded workers are shown, by row id.
    private(set) var expanded = Set<String>()

    func toggleWorkers(of caller: String) {
        if expanded.remove(caller) == nil { expanded.insert(caller) }
    }

    private var entries: [String: Entry] = [:]
    private var layoutRevision: UInt64?
    var luau: LuauAgents? {
        didSet { entries.removeAll(keepingCapacity: true) }
    }

    func state(
        _ sections: [AgentSort.Section<HomeRow>], sort: AgentSort, folded: (String) -> Bool,
        unpaired: [Computer], offlineDevices: Set<String> = [], announcement: Announcement.Message? = nil, now: Date,
        pullRequest: (Home.Workspace) -> Home.PullRequest?
    ) -> HomeListState {
        // Observe layout changes even when every row is cached.
        let current = luau?.preparation.layoutRevision
        if layoutRevision != current {
            entries.removeAll(keepingCapacity: true)
            layoutRevision = current
        }
        let minute = Int(now.timeIntervalSince1970 / 60)
        var state = HomeListState(announcement: announcement, unpaired: unpaired)
        var kept: [String: Entry] = [:]
        for section in sections {
            let key = ChatList.key(section, sort: sort)
            let isFolded = folded(key)
            var rows: [String] = []
            if !isFolded {
                for row in section.items {
                    let grouped = sort == .workspace && !row.favorite
                    let pull = pullRequest(row.workspace)
                    let offline = offlineDevices.contains(row.device)
                    let open = expanded.contains(row.id)
                    let entry: Entry
                    if let old = entries[row.id], old.minute == minute, old.grouped == grouped, old.expanded == open,
                       old.content.face.offline == offline, old.pullRequest == pull, old.row == row {
                        entry = old
                    } else {
                        let content = HomeRowContent.make(row, grouped: grouped, pullRequest: pull, now: now, offline: offline, luau: luau)
                        var workers: [HomeRowContent] = []
                        if case let .chat(item) = row {
                            workers = HomeRowContent.workers(of: item, expanded: open, pullRequest: pullRequest, now: now, offline: offline)
                        }
                        entry = Entry(
                            row: row, grouped: grouped, pullRequest: pull, minute: minute, content: content, expanded: open, workers: workers
                        )
                    }
                    kept[row.id] = entry
                    state.contents[row.id] = entry.content
                    rows.append(row.id)
                    for worker in entry.workers {
                        state.contents[worker.id] = worker
                        state.workers.insert(worker.id)
                        rows.append(worker.id)
                    }
                }
            }
            var header = HomeListSection(
                key: key, title: section.title, count: section.items.count, recentCounts: section.recentCounts, status: section.status,
                starred: section.id == AgentSort.favoritesID, folded: isFolded, rows: rows
            )
            luau?.header(&header)
            state.sections.append(header)
        }
        entries = kept
        return state
    }
}

extension HomeRow {
    /// The workspace the agent runs in.
    var workspace: Home.Workspace {
        switch self {
        case let .chat(item): item.workspace
        case let .agent(item): item.workspace
        }
    }
}
