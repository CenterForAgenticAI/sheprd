import SheprdRemoteCore
import SwiftUI

/// The two reasons a pane can count toward a computer's waiting badge.
/// A question takes precedence even when its chat also has an unread reply.
struct WorkspaceAttention {
    enum Scope: Equatable {
        case shown
        case computer(String)
    }

    private(set) var requests: [HomeRow] = []
    private(set) var replies: [HomeRow] = []

    init(scope: Scope, shown: Set<String>, chats: [ChatItem], agents: [TerminalItem]) {
        func includes(_ device: String) -> Bool {
            shown.contains(device) && (scope == .shown || scope == .computer(device))
        }
        let nested = Set(chats.nested().flatMap { $0.workers.map(\.key) })
        for item in chats where includes(item.computer.device) {
            if item.needsYou {
                requests.append(.chat(item))
            } else if item.unread && item.inboxFolder == .active && !nested.contains(item.key) {
                replies.append(.chat(item))
            }
        }
        func append(_ item: TerminalItem) {
            guard item.route != nil else { return }
            if item.needsYou {
                requests.append(.agent(item))
            } else if item.unread {
                replies.append(.agent(item))
            }
        }
        for item in agents where includes(item.computer.device) {
            if item.agent != nil { append(item) }
            for pane in item.terminal.panes {
                guard let agent = pane.agent, agent.pane == pane.pane, agent.pane != item.agent?.pane,
                      agent.status == .blocked || agent.unread == true else { continue }
                var split = item.terminal
                split.agent = agent
                split.panes = [pane]
                append(TerminalItem(computer: item.computer, workspace: item.workspace, terminal: split))
            }
        }
    }
}

extension HomeRow {
    /// Home identifies a terminal tab. Needs You can show several of its panes.
    var attentionID: String {
        guard case let .agent(item) = self, let pane = item.terminal.agentPane else { return id }
        return "\(id)/\(pane.pane)"
    }
}

struct WorkspaceAttentionList: View {
    @Environment(AppModel.self) private var model
    let scope: WorkspaceAttention.Scope

    var body: some View {
        let computers = model.shownComputers
        let attention = WorkspaceAttention(
            scope: scope,
            shown: model.tagFilter.shown(among: computers),
            chats: model.fleet.chatItems,
            agents: model.fleet.terminalItems
        )
        List {
            if case let .computer(device) = scope, let computer = computers.first(where: { $0.device == device }) {
                Label(model.displayName(computer), systemImage: "desktopcomputer")
                    .font(.headline)
            }
            section("Waiting for you", rows: attention.requests)
            section("Unread replies", rows: attention.replies)
        }
        .overlay {
            if attention.requests.isEmpty && attention.replies.isEmpty {
                ContentUnavailableView("Nothing needs you", systemImage: "checkmark.circle",
                                       description: Text("Requests and unread replies appear here."))
            }
        }
    }

    @ViewBuilder
    private func section(_ title: LocalizedStringKey, rows: [HomeRow]) -> some View {
        if !rows.isEmpty {
            Section(title) {
                ForEach(rows, id: \.attentionID) { row in
                    switch row {
                    case let .chat(item):
                        RouteLink(.chat(item.key, title: item.chat.title)) { ChatRowLabel(item: item) }
                    case let .agent(item):
                        if let route = item.route {
                            RouteLink(route) { AgentTerminalRowLabel(item: item) }
                        }
                    }
                }
            }
        }
    }
}
