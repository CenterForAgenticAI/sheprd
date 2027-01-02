import SheprdRemoteCore
import UIKit

/// What the chat table shows, and what its rows may ask for.
extension ChatTableController {
    func promptAction(_ id: EntryId) -> (() -> Void)? {
        guard let transcript = store.transcript, !transcript.readOnly, let session = transcript.session?.id,
              let entry = transcript.entry(id) ?? store.history.entry(id),
              let point = ResponsePoint.prompt(entry) else { return nil }
        return { [weak self] in
            guard let self, let current = self.store.transcript,
                  current.session?.id == session, !current.readOnly else { return }
            self.actions.fork(point)
        }
    }

    struct Actions {
        var fork: (ResponsePoint) -> Void = { _ in }
        var editPrompt: (EntryId, String) -> Void = { _, _ in }
        var review: (EntryId) -> Void = { _ in }
        var openURL: (URL) -> Void = { _ in }
        var togglePeek: (EntryId) -> Void = { _ in }
        var showFullHere: (EntryId, [ArraySlice<Entry>]) -> Void = { _, _ in }
        var loadEarlier: () -> Void = {}
        var sendNow: (Queued) -> Void = { _ in }
        var editQueued: (Queued) -> Void = { _ in }
        var unqueue: (Queued) -> Void = { _ in }
        var sendChatReply: (@MainActor (String) async -> String?)?
    }

    func promptEditor(_ id: EntryId) -> (() -> Void)? {
        guard let transcript = store.transcript, !transcript.readOnly, let session = transcript.session?.id,
              let entry = transcript.entry(id) ?? store.history.entry(id),
              ResponsePoint.prompt(entry) != nil else { return nil }
        return { [weak self] in
            guard let self, let current = self.store.transcript,
                  current.session?.id == session, !current.readOnly else { return }
            self.actions.editPrompt(id, session)
        }
    }

    struct Config: Equatable {
        var shownTurns: Int
        var filter: TurnFilterState
        var problem: String?
        var refreshing = false
    }

    /// One flattened row rendered in the chat table.
    enum ItemKind {
        case loadMore(nextCount: Int, hidden: Int)
        case truncated
        case divider
        case prompt(turnId: EntryId, text: String, isLatest: Bool, collapsedMeta: String?, spoken: Bool, brief: Brief?, peeked: Bool)
        /// Over the prompt that switched roles.
        case roleSwitch(PromptRole)
        /// Over the answer to a prompt sent in a role.
        case roleByline(AgentRole, agent: String)
        case update(turnId: EntryId, text: String, line: UpdateLine)
        case steps(turnId: EntryId, tools: [Tool], expanded: Bool)
        case tool(Tool)
        case markdownBlock(MarkdownBlock)
        case changes(turnId: EntryId, files: [FileEdits], expanded: Bool)
        case entry(Entry)
        case agentMessage(id: EntryId, text: String, message: AgentMessage)
        case showFullHere(turnId: EntryId)
        case secret(Home.Secret, asked: Bool)
        case queued(Queued)
        case outgoing(Outgoing, computer: String, agent: String)
        case problem(String)
    }

    struct RowModel {
        let id: String
        let kind: ItemKind
        let signature: Int
    }
}
