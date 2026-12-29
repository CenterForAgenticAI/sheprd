package org.sheprd.model

/** Waiting includes both blocked agents and active unread replies. Count each row once. */
class WorkspaceAttention(shown: Set<String>, chats: List<ChatItem>, agents: List<TerminalItem>) {
    private val rows = buildList<HomeRow> {
        val nested = chats.nested().flatMap { it.workers }.mapTo(hashSetOf()) { it.key }
        for (chat in chats) {
            if (chat.computer.device !in shown || chat.inboxFolder != InboxFolder.ACTIVE) continue
            if (chat.needsYou || (chat.unread && chat.key !in nested)) add(HomeRow.Chat(chat))
        }
        for (agent in agents) {
            if (agent.computer.device !in shown || agent.paneId == null) continue
            if (agent.needsYou || agent.unread) add(HomeRow.AgentTerminal(agent))
        }
    }.partition { it.needsYou }

    val requests = rows.first
    val replies = rows.second
}
