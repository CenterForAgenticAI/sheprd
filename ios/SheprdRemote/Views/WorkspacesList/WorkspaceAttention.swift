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
        for item in agents where includes(item.computer.device) && item.route != nil {
            if item.needsYou {
                requests.append(.agent(item))
            } else if item.unread {
                replies.append(.agent(item))
            }
        }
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
            agents: model.fleet.agentTerminals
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
                ForEach(rows) { row in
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
