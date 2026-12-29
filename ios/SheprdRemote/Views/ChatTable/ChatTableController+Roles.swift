import SheprdRemoteCore

extension ChatTableController {
    static func roleBylineSignature(_ role: AgentRole, agent: String) -> Int {
        var h = Hasher()
        h.combine(role)
        h.combine(agent)
        return h.finalize()
    }
}

/// Which role each prompt of the chat was sent in, worked out again only when
/// a prompt or the role changes: the table reads it with every streamed word.
@MainActor
final class PromptRoleCache {
    private var roles: Roles?
    private var turns: [EntryId] = []
    private var found: [EntryId: PromptRole] = [:]

    /// `turns` are the chat's, and `isUpdate` says which of them Sheprd's own
    /// update woke: a switch shows over the person's next prompt instead.
    func resolve(_ roles: Roles?, turns: [ArraySlice<Entry>], isUpdate: (Entry) -> Bool) -> [EntryId: PromptRole] {
        guard let roles, roles.stretches.contains(where: { $0.role != nil }) else { return [:] }
        let opening = turns.compactMap(\.first)
        let ids = opening.map(\.id)
        if roles == self.roles, ids == self.turns { return found }
        let prompts = opening.filter { entry in
            guard case .user = entry.kind else { return false }
            return !isUpdate(entry)
        }
        self.roles = roles
        self.turns = ids
        found = PromptRole.of(roles, prompts: prompts.map(\.id))
        return found
    }
}
