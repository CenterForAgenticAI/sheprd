package org.sheprd.model

/** Waiting includes both blocked agents and active unread replies. Count each row once. */
class WorkspaceAttention(shown: Set<String>, chats: List<ChatItem>, agents: List<TerminalItem>) {
    private val rows = buildList<HomeRow> {
        val nested = chats.nested().flatMap { it.workers }.mapTo(hashSetOf()) { it.key }
        for (chat in chats) {
            if (chat.computer.device !in shown || chat.inboxFolder != InboxFolder.ACTIVE) continue
            if (chat.needsYou || (chat.unread && chat.key !in nested)) add(HomeRow.Chat(chat))
        }
        for (item in agents) {
            if (item.computer.device !in shown) continue
            if ((item.needsYou || item.unread) && item.paneId != null) add(HomeRow.AgentTerminal(item))
            for (pane in item.terminal.panes) {
                val agent = pane.agent ?: continue
                if (agent.pane != pane.pane || agent.pane == item.agent?.pane) continue
                if (agent.status != Home.AgentStatus.BLOCKED && agent.unread != true) continue
                val split = item.terminal.copy(agent = agent, panes = listOf(pane))
                add(HomeRow.AgentTerminal(item.copy(terminal = split)))
            }
        }
    }.partition { it.needsYou }

    val requests = rows.first
    val replies = rows.second
}
