import Foundation
import SheprdRemoteCore

/// A chat row with where it lives, for lists across computers.
struct ChatItem: Identifiable, Hashable {
    let computer: Computer
    let workspace: Home.Workspace
    let chat: Home.ChatRow
    /// This phone answered its question; the answer is on its way.
    var answered = false
    /// This phone asked its stopped agent to start again.
    var restarting = false
    /// When the agent last answered: the computer's time, else when this
    /// phone saw it.
    var lastAnswer: Date?
    /// The composer holds something not sent yet.
    var drafted = false
    /// The agents this chat's agent runs, listed under its row (`nested`).
    var workers: [ChatItem] = []

    var id: String { "\(computer.device)/\(chat.pane)" }
    var key: PaneKey { PaneKey(device: computer.device, pane: chat.pane) }

    /// The question waiting, with its options.
    var question: Permission? { answered ? nil : chat.summary?.question }
    var needsYou: Bool { question != nil || (!answered && chat.status == .blocked) }
    /// In a turn, or the turn ended with something it started, such as a
    /// background shell, still running.
    var working: Bool {
        !needsYou && (chat.status == .working || chat.summary?.status == .working || chat.summary?.stillRunning == true)
    }
    /// It replied since anyone last read it, on any device.
    var unread: Bool { chat.unread == true }
    /// Whether Unread Only lists it: unread itself, or leading to a worker
    /// that waits on the person.
    var listsAsUnread: Bool { unread || workers.contains(where: \.needsYou) }
    /// What its row says of where it stands.
    var statusLine: ChatStatusLine {
        waitsOn > 0 ? .waiting(on: waitsOn) : ownLine
    }
    private var ownLine: ChatStatusLine {
        .of(chat, answered: answered, restarting: restarting, lastAnswer: lastAnswer)
    }
    /// How many of its workers still work while it is at rest itself.
    var waitsOn: Int {
        guard !workers.isEmpty, chat.summary?.stillRunning != true, [.idle, .finished].contains(ownLine.glyph) else { return 0 }
        return workers.count(where: \.working)
    }
}

extension [ChatItem] {
    /// These with every managed agent among its caller's `workers` instead
    /// of on its own: the ones waiting on the person and the busy first, those
    /// with a question last, where it shows in full.
    func nested() -> [ChatItem] {
        guard contains(where: { $0.chat.managed == true }) else { return self }
        var callers: [PaneKey: PaneKey] = [:]
        // Account sees every folder. A caller put away in another folder
        // cannot stand in for a visible worker.
        for (device, chats) in Dictionary(grouping: self, by: \.computer.device) {
            for items in Dictionary(grouping: chats, by: \.inboxFolder).values {
                for (pane, caller) in AgentNesting.callers(of: items.map(\.chat)) {
                    callers[PaneKey(device: device, pane: pane)] = PaneKey(device: device, pane: caller)
                }
            }
        }
        let workers = Dictionary(grouping: filter { callers[$0.key] != nil }, by: { callers[$0.key] })
        return compactMap { item in
            guard callers[item.key] == nil else { return nil }
            guard let mine = workers[item.key] else { return item }
            var item = item
            item.workers = mine.filter { $0.needsYou && $0.question == nil } + mine.filter(\.working)
                + mine.filter { !$0.needsYou && !$0.working } + mine.filter { $0.question != nil }
            return item
        }
    }
}

enum FleetError: Error, LocalizedError {
    case offline(String)
    /// A call to one of the demo's computers (`DemoFleet`).
    case demo

    var errorDescription: String? {
        switch self {
        case let .offline(name): "\(name) is not connected."
        case .demo: "This is a demo, so nothing is sent. Pair a computer to use it for real."
        }
    }
}

/// A terminal tab with where it lives.
struct TerminalItem: Identifiable, Hashable {
    let computer: Computer
    let workspace: Home.Workspace
    let terminal: Home.TerminalRow

    var id: String { "\(computer.device)/\(terminal.tab)" }

    /// The agent Herdr detects in it, such as `claude` run in a shell.
    var agent: Home.TerminalRow.DetectedAgent? { terminal.agent }
    var title: String { agent?.title ?? terminal.label }
    /// What closing its row closes: the whole tab.
    var closeTarget: CloseTarget? {
        terminal.firstPane.map { .tab(id: id, pane: PaneKey(device: computer.device, pane: $0.pane), title: terminal.label) }
    }
    var needsYou: Bool { agent?.status == .blocked }
    /// When the computer saw its agent last change state.
    var changed: Date? { agent?.changedMs.map { Date(timeIntervalSince1970: Double($0) / 1000) } }
    var working: Bool { agent?.status == .working }
    /// It finished since anyone last looked at it, on any device.
    var unread: Bool { agent?.unread == true }

    /// Keep the tab available for replies on older computers that only
    /// report the sibling's transcript. Never use another pane's star.
    func selecting(_ key: PaneKey, pending: PendingFavorites<PaneKey>) -> TerminalItem? {
        guard computer.device == key.device, terminal.panes.contains(where: { $0.pane == key.pane }) else { return nil }
        var tab = terminal
        tab.agent = terminal.agent(in: key.pane)
        if let selected = tab.agent {
            tab.agent?.favorite = pending.favorite(for: key, server: selected.favorite == true)
        }
        return TerminalItem(computer: computer, workspace: workspace, terminal: tab)
    }

    /// Where a list opens it: an agent's conversation, when its computer
    /// shows it as a chat, else the agent's pane, else the focused one.
    var route: Route? {
        if let agent, agent.opensAsChat, let pane = terminal.agentPane {
            return .chat(PaneKey(device: computer.device, pane: pane.pane), title: title)
        }
        return terminalRoute
    }

    /// The terminal itself, at the agent's pane or the focused one.
    var terminalRoute: Route? {
        terminal.agentPane.map { .term(PaneKey(device: computer.device, pane: $0.pane), title: terminal.label) }
    }
}

extension Home {
    /// Sheprd still reports signing requests, accounts and host sharing
    /// when Herdr cannot supply the workspace list.
    var suppliesWorkspaces: Bool { connected || !workspaces.isEmpty }

    func keepingWorkspaces(from previous: Home) -> Self {
        var report = self
        report.workspaces = previous.workspaces
        report.waiting = previous.waiting
        report.working = previous.working
        return report
    }
}

extension Fleet {
    /// State of the subscription on this connection. A failure does not
    /// invalidate the last usable list of workspaces.
    enum HomeState: Sendable {
        case waiting, current, unreachable, refused

        var failed: Bool { self == .unreachable || self == .refused }
    }

    struct Machine: Identifiable, Sendable {
        /// A device id may be reused after a computer is forgotten and paired again.
        let pairingID = UUID()
        var computer: Computer
        var status: LinkStatus = .connecting
        /// Changes even when a reconnect reaches the same address.
        var connectionID: UUID?
        var lastKnownStatus: LinkStatus?
        /// Distinguishes replacements and in-place edits without comparing every chat.
        private(set) var homeRevision = UUID()
        var home: Home? {
            didSet { homeRevision = UUID() }
        }
        var homeState: HomeState = .waiting
        var stale: Bool { homeState != .current }
        /// Sheprd can answer Host Sharing requests even when Herdr's
        /// workspace list is stale. A cached report alone is insufficient.
        var canReviewHostSharing: Bool {
            guard case .online = status else { return false }
            return switch homeState {
            case .current, .unreachable: true
            case .waiting, .refused: false
            }
        }
        /// When the computer last sent `home`.
        var updated: Date?
        /// When `updated` was last persisted to `last-seen.json`.
        var lastSeenSaved: Date?
        /// When this phone saw its chats answer, for a computer that does
        /// not date them itself.
        var answers = AnswerTimes()
        /// `home` came over the link now up, so the next one shows what
        /// changed in between as it happened.
        var watching: Bool { homeState == .current }
        var id: String { computer.device }
        var presentedStatus: LinkStatus { status.presented(lastKnown: lastKnownStatus) }
        /// A failed reconnect says nothing about whether access was restored.
        var pairingRevoked: Bool {
            if case .online = status { return false }
            return status == .revoked || lastKnownStatus == .revoked
        }
        /// A live subscription can still report that Herdr is unreachable.
        /// Until a report arrives, a cached Home says nothing about this link.
        var workspaceState: HomeState {
            guard watching else { return homeState }
            guard let home else { return .waiting }
            return home.connected ? .current : .unreachable
        }
        var hasCurrentHome: Bool { workspaceState == .current }
        var hasWorkspaceSnapshot: Bool { home?.suppliesWorkspaces == true }

        static func cached(_ computer: Computer, in cache: Cache) -> Self {
            let lastSeen = cache.lastSeen(computer.device)
            return Self(
                computer: computer,
                lastKnownStatus: cache.lastLinkStatus(computer.device),
                home: cache.home(computer.device).flatMap { $0.suppliesWorkspaces ? $0 : nil },
                updated: lastSeen,
                lastSeenSaved: lastSeen,
                answers: cache.answers(computer.device)
            )
        }

        /// Keep live reports and link changes. A replacement pairing must
        /// never inherit the old pairing’s snapshot or answer dates.
        mutating func restore(_ snapshot: Self, for pairing: UUID) -> Bool {
            guard pairingID == pairing, !pairingRevoked else { return false }
            if let home, home.suppliesWorkspaces {
                // The live list won the race. Older computers omit answer dates.
                return answers.restoreMissing(from: snapshot.answers, in: home)
            }
            guard let saved = snapshot.home else { return false }
            home = home?.keepingWorkspaces(from: saved) ?? saved
            answers = snapshot.answers
            updated = snapshot.updated
            lastSeenSaved = snapshot.lastSeenSaved
            if lastKnownStatus == nil { lastKnownStatus = snapshot.lastKnownStatus }
            return true
        }

        /// The computer answered and runs a Sheprd too old for this app. A
        /// cached `home` may predate an update, so only a fresh one counts.
        var needsUpdate: Bool { !stale && home?.needsUpdate == true }
    }

    /// Last known commands and skills for `agent` on `device` in `folder`/`repository`.
    /// Workspace skills (`skill:*`) are only returned from chats in the same project;
    /// chats from other projects contribute non-skill built-in commands only.
    func knownCommands(
        device: String,
        agent: String,
        folder: String? = nil,
        repository: NewSources.Repository? = nil
    ) async -> [SlashCommand] {
        let key = ComposerChoice.agentCommandKey(agent)
        guard !device.isEmpty, !key.isEmpty else { return [] }
        let workspaces = machines.first(where: { $0.id == device })?.home?.workspaces ?? []
        let split = ComposerChoice.projectWorkspaces(workspaces, folder: folder, repository: repository)

        func panes(in list: [Home.Workspace]) -> [String] {
            list.flatMap { workspace in
                workspace.chats.compactMap { chat in
                    ComposerChoice.agentCommandKey(chat.agent) == key ? chat.pane : nil
                }
            }
        }

        let samePanes = panes(in: split.same)
        let otherPanes = panes(in: split.other)

        for pane in samePanes {
            if let transcript = chats[PaneKey(device: device, pane: pane)]?.transcript,
               ComposerChoice.agentCommandKey(transcript.agent) == key,
               !transcript.commands.isEmpty {
                return transcript.commands
            }
        }

        if DemoFleet.owns(device) {
            for pane in samePanes {
                if let sample = DemoFleet.transcript(PaneKey(device: device, pane: pane)),
                   !sample.commands.isEmpty {
                    return sample.commands
                }
            }
            for pane in otherPanes {
                if let sample = DemoFleet.transcript(PaneKey(device: device, pane: pane)) {
                    let nonSkill = ComposerChoice.withoutSkills(sample.commands)
                    if !nonSkill.isEmpty { return nonSkill }
                }
            }
            return []
        }

        var liveFallback: [SlashCommand]?
        for pane in otherPanes {
            if let transcript = chats[PaneKey(device: device, pane: pane)]?.transcript,
               ComposerChoice.agentCommandKey(transcript.agent) == key {
                let nonSkill = ComposerChoice.withoutSkills(transcript.commands)
                if !nonSkill.isEmpty {
                    liveFallback = nonSkill
                    break
                }
            }
        }
        if liveFallback == nil {
            for store in chats.values where store.key.device == device {
                if let transcript = store.transcript,
                   ComposerChoice.agentCommandKey(transcript.agent) == key {
                    let nonSkill = ComposerChoice.withoutSkills(transcript.commands)
                    if !nonSkill.isEmpty {
                        liveFallback = nonSkill
                        break
                    }
                }
            }
        }

        let cache = self.cache
        let fallback = liveFallback
        let task = Task.detached(priority: .utility) { () -> [SlashCommand] in
            for pane in samePanes {
                if Task.isCancelled { return [] }
                if let cached = cache.chat(device, pane: pane), !cached.transcript.commands.isEmpty {
                    return cached.transcript.commands
                }
            }
            if let fallback { return fallback }
            for pane in otherPanes {
                if Task.isCancelled { return [] }
                if let cached = cache.chat(device, pane: pane) {
                    let nonSkill = ComposerChoice.withoutSkills(cached.transcript.commands)
                    if !nonSkill.isEmpty { return nonSkill }
                }
            }
            return []
        }
        return await withTaskCancellationHandler {
            await task.value
        } onCancel: {
            task.cancel()
        }
    }
}

extension Fleet {
    // MARK: Lists

    var chatItems: [ChatItem] {
        machines.flatMap { machine in
            (machine.home?.workspaces ?? []).flatMap { workspace in
                workspace.chats.map { chat in
                    let key = PaneKey(device: machine.computer.device, pane: chat.pane)
                    var chat = chat
                    chat.favorite = pendingFavorites.favorite(for: key, server: chat.favorite == true)
                    let answered = chat.summary?.question.map { pending.answered(key, permission: $0.id) } ?? false
                    let ended = chat.summary?.lastTurnEndedMs.map { Date(timeIntervalSince1970: Double($0) / 1000) }
                    return ChatItem(
                        computer: machine.computer,
                        workspace: workspace,
                        chat: chat,
                        answered: answered,
                        restarting: chat.summary?.status.restarts == true && pending.restarting(key),
                        lastAnswer: ended ?? machine.answers[chat.pane],
                        drafted: draftedPanes.contains(key)
                    )
                }
            }
        }
    }

    var terminalItems: [TerminalItem] {
        machines.flatMap { machine in
            (machine.home?.workspaces ?? []).flatMap { workspace in
                workspace.terminals.map { terminal in
                    var terminal = terminal
                    if let pane = terminal.agent?.pane {
                        let key = PaneKey(device: machine.computer.device, pane: pane)
                        let favorite = pendingFavorites.favorite(for: key, server: terminal.agent?.favorite == true)
                        terminal.agent?.favorite = favorite
                    }
                    return TerminalItem(computer: machine.computer, workspace: workspace, terminal: terminal)
                }
            }
        }
    }

    /// Terminal tabs with an agent in them, listed beside the chats.
    var agentTerminals: [TerminalItem] { terminalItems.filter { $0.agent != nil } }

    var waiting: Int { machines.reduce(0) { $0 + ($1.home?.waiting ?? 0) } }
}
