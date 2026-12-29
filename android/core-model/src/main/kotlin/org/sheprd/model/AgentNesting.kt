package org.sheprd.model

/** Which chats list under the chat whose agent runs them, by the rules of iOS's `AgentNesting`. */
object AgentNesting {
    /** The most workers listed under their caller before the rest fold into a line of their own. */
    const val SHOWN = 3

    /**
     * The pane each managed chat of [rows] lists under. The rows are one
     * computer's, those a list shows: a chat whose caller is not among them
     * keeps its own row, as does a starred one. A worker's own workers list
     * beside it, under the chat that began it all.
     */
    fun callers(rows: List<Home.ChatRow>): Map<String, String> {
        if (rows.none { it.nests }) return emptyMap()
        val targets = rows.filter { !it.labelTarget.isNullOrEmpty() }.associateBy { it.labelTarget }
        return buildMap {
            for (row in rows) {
                if (!row.nests) continue
                val top = topOf(row, targets) ?: continue
                if (top.pane != row.pane) put(row.pane, top.pane)
            }
        }
    }

    /** The first chat of [row]'s chain; null for chats that name each other, which have none. */
    private fun topOf(row: Home.ChatRow, targets: Map<String?, Home.ChatRow>): Home.ChatRow? {
        val seen = mutableSetOf(row.pane)
        var top = row
        while (top.nests) {
            val parent = (top.creator ?: top.coordinator)?.let { targets[it] } ?: return top
            if (!seen.add(parent.pane)) return null
            top = parent
        }
        return top
    }

    private val Home.ChatRow.nests: Boolean get() = managed && favorite != true
}

/**
 * These with every managed agent among its caller's [ChatItem.workers]
 * instead of on its own: the ones waiting on the person and the busy first,
 * those with a question last, where it shows in full.
 */
fun List<ChatItem>.nested(): List<ChatItem> {
    if (none { it.chat.managed }) return this
    val callers = buildMap {
        // A caller put away in another folder cannot stand in for a visible worker.
        for ((group, items) in this@nested.groupBy { it.computer.device to it.inboxFolder }) {
            val device = group.first
            for ((pane, caller) in AgentNesting.callers(items.map { it.chat })) put(PaneKey(device, pane), PaneKey(device, caller))
        }
    }
    val workers = filter { it.key in callers }.groupBy { callers[it.key] }
    return filter { it.key !in callers }.map { item ->
        val mine = workers[item.key] ?: return@map item
        item.copy(
            workers = mine.sortedBy {
                when {
                    it.question != null -> 3
                    it.needsYou -> 0
                    it.busy -> 1
                    else -> 2
                }
            },
        )
    }
}
