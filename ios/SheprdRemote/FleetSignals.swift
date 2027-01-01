import Foundation
import Observation
import SheprdGitHub
import SheprdRemoteCore
import WidgetKit

/// Low-frequency, value-deduplicated signals derived from `Fleet.machines`.
///
/// SwiftUI views mounted at the root or in toolbars (`RootView` badge,
/// `ConnectionToast`, `AgentFilterMenu`, `GitHubIssueRefresh`) read from
/// `FleetSignals` instead of `Fleet.machines`. Because each property is only
/// written when its value actually changes, routine 0.3 s agent status and
/// load reports never trigger SwiftUI ViewGraph invalidations or UIKit trait
/// cascades while scrolling.
@MainActor
@Observable
final class FleetSignals {
    struct MachineConnection: Equatable {
        let id: String
        let computer: Computer
        let presentedStatus: LinkStatus
        let status: LinkStatus
        var isOnline: Bool { if case .online = status { true } else { false } }
        let homeFailed: Bool
        /// A fresh `home` says the computer's Sheprd is too old for this app.
        let needsUpdate: Bool
        /// Set only when offline, so online heartbeat timestamps never invalidate.
        let offlineSince: Date?

        static func == (lhs: MachineConnection, rhs: MachineConnection) -> Bool {
            lhs.id == rhs.id
                && lhs.computer.name == rhs.computer.name
                && lhs.presentedStatus == rhs.presentedStatus
                && lhs.status == rhs.status
                && lhs.homeFailed == rhs.homeFailed
                && lhs.needsUpdate == rhs.needsUpdate
                && lhs.offlineSince == rhs.offlineSince
        }
    }

    struct FilterWorkspace: Equatable {
        let device: String
        let id: String
        let label: String
        let branch: String?
        let repositoryName: String
        let runsAgent: Bool
    }

    /// A stale home can be older than the latest push. Only a live count
    /// (including zero) replaces the badge for that computer.
    struct ComputerBadge: Equatable {
        let fingerprint: Fingerprint
        let liveCount: Int?
    }

    private(set) var badges: [ComputerBadge] = []
    private(set) var recapItems: [MorningRecap.Item] = []
    private(set) var waiting = 0
    private(set) var connections: [MachineConnection] = []
    /// Use the last confirmed state during retries, just as the account sheet does.
    var offlineDevices: Set<String> {
        Set(connections.compactMap { connection in
            if connection.homeFailed { return connection.id }
            if case .offline = connection.presentedStatus { return connection.id }
            return nil
        })
    }

    /// The GitHub accounts each computer offers (`github_hosts`), for the
    /// avatar, which changes without the links changing.
    private(set) var gitHubAccounts: [[Home.GitHubAccount]] = []
    /// The commits waiting for this phone's signature, by computer.
    private(set) var signatures: [String: [String]] = [:]
    struct HostRequest: Identifiable, Equatable {
        let id: UUID
        let device: String
        let name: String
    }
    private(set) var hostRequests: [HostRequest] = []
    private(set) var gitHubRepositories: [String] = []
    private(set) var filterWorkspaces: [FilterWorkspace] = []

    func recordBadge(in defaults: UserDefaults?) -> Int {
        var counts = BadgeCounts.load(from: defaults)
        var paired = Set<String>()
        for badge in badges {
            let id = badge.fingerprint.hex
            paired.insert(id)
            if let count = badge.liveCount { counts.set(count, for: id) }
        }
        counts.keep(only: paired)
        counts.save(to: defaults)
        return counts.total
    }

    func update(from machines: [Fleet.Machine]) {
        let nextWaiting = machines.reduce(0) { $0 + ($1.home?.waiting ?? 0) }
        if waiting != nextWaiting { waiting = nextWaiting }
        let nextBadges = machines.compactMap { machine -> ComputerBadge? in
            guard !machine.pairingRevoked else { return nil }
            return ComputerBadge(fingerprint: machine.computer.fingerprint, liveCount: machine.hasCurrentHome ? machine.home?.waiting : nil)
        }
        if badges != nextBadges { badges = nextBadges }

        let nextConnections: [MachineConnection] = machines.map { machine in
            let presented = machine.presentedStatus
            let offlineSince: Date? = if case .offline = presented { machine.updated } else { nil }
            return MachineConnection(
                id: machine.id,
                computer: machine.computer,
                presentedStatus: presented,
                status: machine.status,
                homeFailed: machine.homeState.failed,
                needsUpdate: machine.needsUpdate,
                offlineSince: offlineSince
            )
        }
        if connections != nextConnections { connections = nextConnections }
        let nextAccounts = machines.map { $0.home?.githubHosts ?? [] }
        if gitHubAccounts != nextAccounts { gitHubAccounts = nextAccounts }
        let nextSignatures = machines.reduce(into: [String: [String]]()) { all, machine in
            if let waiting = machine.home?.signatures, !waiting.isEmpty { all[machine.id] = waiting }
        }
        if signatures != nextSignatures { signatures = nextSignatures }

        let requests = machines.compactMap { machine -> HostRequest? in
            guard machine.homeState.receivedReport, case .online = machine.status,
                  let id = machine.home?.hostRequest else { return nil }
            return HostRequest(id: id, device: machine.id, name: machine.computer.name)
        }
        if requests != hostRequests { hostRequests = requests }

        var nextRecap: [MorningRecap.Item] = []
        var repoSet = Set<String>()
        var nextWorkspaces: [FilterWorkspace] = []
        for machine in machines {
            for ws in machine.home?.workspaces ?? [] {
                if !machine.stale, case .online = machine.status, let badge = ws.pullRequest,
                   let item = MorningRecap.Item(badge, desktopSeen: machine.home?.recapSeen) {
                    nextRecap.append(item)
                }
                if let gh = ws.github, GitHubHost(gh.host)?.name == "github.com" {
                    repoSet.insert("\(gh.owner)/\(gh.repo)".lowercased())
                }
                nextWorkspaces.append(FilterWorkspace(
                    device: machine.id,
                    id: ws.id,
                    label: ws.label,
                    branch: ws.branch,
                    repositoryName: ws.repositoryName,
                    runsAgent: !ws.chats.isEmpty || ws.terminals.contains { $0.agent != nil }
                ))
            }
        }
        let nextRepos = repoSet.sorted()
        if gitHubRepositories != nextRepos { gitHubRepositories = nextRepos }
        if recapItems != nextRecap { recapItems = nextRecap }
        if filterWorkspaces != nextWorkspaces { filterWorkspaces = nextWorkspaces }
    }
}

extension Fleet {
    /// Writes what widgets, Controls, Siri, Spotlight, and the share
    /// extension show, and reloads the widgets when it changed.
    func publishSummary() {
        // Widgets, Siri, and Spotlight offer only real computers' chats.
        guard !demo, let onSummary else { return }
        let chats = chatItems.map { item in
            WidgetSummary.Chat(
                device: item.computer.device,
                computerId: item.computer.fingerprint.hex,
                computer: item.computer.name,
                pane: item.chat.pane,
                title: item.chat.title,
                workspace: item.workspace.label,
                workspaceId: item.workspace.id,
                agent: item.chat.agent,
                needsYou: item.needsYou,
                working: item.working,
                question: item.question.map { question in
                    WidgetSummary.Question(
                        permission: question.id,
                        title: question.title,
                        options: question.options.prefix(4).map { .init(id: $0.id, name: $0.name, kind: $0.kind) }
                    )
                }
            )
        }
        summaries.submit(FleetSummary(chats: chats, machines: machines), publish: onSummary)
    }
}

struct FleetSummary: Sendable {
    let chats: [WidgetSummary.Chat]
    let machines: [Fleet.Machine]

    /// Protected homes can be unreadable even though the widget file is
    /// writable. Only carry forward chats that still belong to this pairing.
    func merging(_ previous: WidgetSummary) -> WidgetSummary {
        var paired: [String: String] = [:]
        var unknown = Set<String>()
        for machine in machines where !machine.pairingRevoked {
            paired[machine.id] = machine.computer.fingerprint.hex
            if !machine.hasWorkspaceSnapshot { unknown.insert(machine.id) }
        }
        // A revoked computer can still have a populated Home on the phone.
        var shared = chats.filter { paired[$0.device] == $0.computerId }
        shared.append(contentsOf: previous.chats.lazy.filter {
            unknown.contains($0.device) && paired[$0.device] == $0.computerId
        })
        return WidgetSummary(chats: shared, updated: .now)
    }

    @concurrent
    func write() async -> (WidgetSummary, Bool) {
        let summary = merging(.load())
        let changed = summary.save()
        var snapshots: [String: [ShareOptionsCache.CachedWorkspace]] = [:]
        for machine in machines {
            if machine.pairingRevoked {
                snapshots[machine.computer.fingerprint.hex] = []
            } else if let home = machine.home, home.suppliesWorkspaces {
                snapshots[machine.computer.fingerprint.hex] = home.workspaces.map(
                    ShareOptionsCache.CachedWorkspace.init(workspace:)
                )
            }
        }
        ShareOptionsCache.recordWorkspaces(snapshots)
        WatchLink.shared.publish(summary)
        return (summary, changed)
    }
}

/// Keep at most one write and one replacement in flight. An older
/// background write must never finish after its successor.
@MainActor
final class FleetSummaries {
    private var pending: FleetSummary?
    private var writing = false

    func submit(_ snapshot: FleetSummary, publish: @escaping (WidgetSummary) -> Void) {
        pending = snapshot
        guard !writing else { return }
        writing = true
        Task {
            defer { writing = false }
            while let next = pending {
                pending = nil
                let (summary, changed) = await next.write()
                if changed { WidgetCenter.shared.reloadTimelines(ofKind: WidgetSummary.kind) }
                if pending == nil { publish(summary) }
            }
        }
    }
}
