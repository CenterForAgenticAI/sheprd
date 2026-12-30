#if DEBUG
import SheprdRemoteCore
import SwiftUI

extension CatalogSamples {
    /// The roles Sheprd ships, as a computer lists them.
    static let roles: [RoleBrief] = [
        RoleBrief(id: "builder", name: "Builder", icon: "hammer", color: "orange", instructions: "You are the builder: you turn what is asked into working, tested code."),
        RoleBrief(id: "reviewer", name: "Reviewer", icon: "eye", color: "blue", instructions: "You are the reviewer: you find what is wrong with a change before it ships.", modes: ["read-only"]),
        RoleBrief(id: "security-auditor", name: "Security auditor", icon: "shield", color: "teal", instructions: "You are the security auditor: you look for ways this code could be abused, so that they can be fixed.", modes: ["read-only"]),
        RoleBrief(id: "planner", name: "Planner", icon: "map", color: "purple", instructions: "You are the planner: you work out how something should be done before anyone builds it.", modes: ["plan"]),
        RoleBrief(id: "debugger", name: "Debugger", icon: "bug", color: "pink", instructions: "You are the debugger: you find out why something fails, then fix the cause."),
    ]
    static let auditor = roles[2].role

    /// Rows of agents acting in a role.
    static let roleRows: [ChatItem] = zip(chats.filter { $0.chat.summary != nil && $0.question == nil }, [roles[2], roles[3]]).map { item, brief in
        var chat = item.chat
        chat.summary?.role = brief.role
        return ChatItem(computer: item.computer, workspace: item.workspace, chat: chat, lastAnswer: item.lastAnswer)
    }
}

/// What an agent acts as, everywhere it shows but in lists.
struct CatalogRoles: View {
    @State private var picking = false
    @State private var current: AgentRole? = CatalogSamples.auditor

    var body: some View {
        CatalogSection(title: "Role badges", note: "A white mark on the role's color; none for no role. Medium 28 in the title and the sheet, small 20 in rows and the conversation.") {
            HStack(spacing: Tokens.Space.l) {
                ForEach(CatalogSamples.roles) { RoleBadge(role: $0.role) }
                RoleBadge(role: CatalogSamples.auditor, side: Tokens.Size.agentIconSmall)
            }
        }
        CatalogSection(title: "Role in a chat", note: "The badge in the title opens the roles. A line marks a switch, and the role is named over each answer.") {
            ChatTitleRibbon(
                title: "Rate limits for login", subtitle: "Opus 5.6 · High", role: current.map { role in RibbonRole(role: role) { picking = true } },
                favorite: nil, canOpenSession: true, openSession: {}, toggleFavorite: {}
            )
            Button("Pick a role") { picking = true }
            RoleSwitchLine(prompt: PromptRole(role: CatalogSamples.auditor, was: nil, switched: true))
            RoleSwitchLine(prompt: PromptRole(role: CatalogSamples.auditor, was: CatalogSamples.roles[0].role, switched: true))
            RoleByline(role: CatalogSamples.auditor, agent: "Claude")
        }
        .sheet(isPresented: $picking) {
            RoleSheet(current: current, enabled: true, load: { RoleList(roles: CatalogSamples.roles) }, pick: { current = $0?.role })
                .presentationDetents([.medium, .large])
        }
    }
}
#endif
