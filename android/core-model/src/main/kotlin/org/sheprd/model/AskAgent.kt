package org.sheprd.model

import kotlinx.serialization.Serializable

/** What a computer's finder chat starts with: every place this phone knows, one a line ([AskAgent.places]). */
@Serializable
data class Find(val places: String)

/**
 * A temporary agent chat that looks for what a search missed, such as a typo or a half-remembered
 * name. It may not reach every computer, so it is told what this phone lists of all of them, each
 * with a [ScreenLink] its answer can open.
 */
object AskAgent {
    const val MAX_LINES = 400
    const val MAX_BYTES = 48 * 1024
    private const val MAX_FIELD = 120
    private const val MAX_TITLE = 40

    fun prompt(query: String): String = "Find “${oneLine(query, MAX_FIELD)}”. I searched Sheprd and nothing matched."

    fun request(query: String, home: String, agent: String, places: String) = NewWorkspaceRequest(
        cwd = home,
        agent = agent,
        prompt = prompt(query),
        title = "Find: ${oneLine(query, MAX_TITLE)}",
        separate = true,
        find = Find(places),
    )

    /**
     * Every chat, agent, and workspace without one that [homes] list, one a line: those that need
     * the person first, then the most recent. [pullTitles] are the pull requests' titles by URL.
     * As many whole lines as fit in [maxLines] and [maxBytes].
     */
    fun places(
        homes: List<Pair<Computer, Home?>>,
        pullTitles: Map<String, String> = emptyMap(),
        maxLines: Int = MAX_LINES,
        maxBytes: Int = MAX_BYTES,
    ): String {
        val rows = mutableListOf<HomeRow>()
        val bare = mutableListOf<Pair<Computer, Home.Workspace>>()
        for ((computer, home) in homes) {
            for (workspace in home?.workspaces.orEmpty()) {
                val agents = workspace.terminals.map { TerminalItem(computer, workspace, it) }
                    .filter { it.agent != null && it.paneId != null }
                workspace.chats.mapTo(rows) { HomeRow.Chat(ChatItem(computer, workspace, it)) }
                agents.mapTo(rows) { HomeRow.AgentTerminal(it) }
                if (workspace.chats.isEmpty() && agents.isEmpty()) bare += computer to workspace
            }
        }
        rows.sortWith(compareByDescending<HomeRow> { it.needsYou }.thenByDescending { it.recencyMs })
        val lines = rows.asSequence().mapNotNull { line(it, pullTitles) } +
            bare.asSequence().map { (computer, workspace) ->
                line("", workspace, computer, "", "workspace", workspace.id, pullTitles)
            }
        val text = StringBuilder()
        var bytes = 0
        for (line in lines.take(maxLines)) {
            bytes += line.toByteArray(Charsets.UTF_8).size + 1
            if (bytes > maxBytes) break
            text.append(line).append('\n')
        }
        return text.toString()
    }

    private fun line(row: HomeRow, pullTitles: Map<String, String>): String? {
        val pane = row.paneKey?.pane ?: return null
        val (title, status) = when (row) {
            is HomeRow.Chat -> RowText.title(row.item) to row.item.chat.status
            is HomeRow.AgentTerminal -> row.item.title to row.item.agent?.status
        }
        val opensAsChat = row is HomeRow.Chat || (row as? HomeRow.AgentTerminal)?.item?.opensAsChat == true
        val state = when {
            row.needsYou -> Home.AgentStatus.BLOCKED
            row.working -> Home.AgentStatus.WORKING
            else -> status
        }
        val said = state?.takeIf { it != Home.AgentStatus.UNKNOWN }?.label.orEmpty().lowercase()
        return line(title, row.workspace, row.computer, said, if (opensAsChat) "chat" else "term", pane, pullTitles)
    }

    private fun line(
        title: String,
        workspace: Home.Workspace,
        computer: Computer,
        status: String,
        kind: String,
        id: String,
        pullTitles: Map<String, String>,
    ): String {
        fun named(name: String, value: String?) = value?.takeIf { it.isNotBlank() }?.let { "$name $it" }.orEmpty()
        val pull = workspace.pullRequest
        val fields = listOf(
            title,
            named("space", workspace.label),
            named("branch", workspace.branch),
            pull?.let { "PR #${it.number} ${pullTitles[it.url].orEmpty()}" }.orEmpty(),
            computer.name,
            status,
        ).map { oneLine(it, MAX_FIELD) }.filter { it.isNotEmpty() }
        return "- " + (fields + ScreenLink.write(kind, id, computer.fingerprint)).joinToString(" · ")
    }

    /** [text] on one line, its runs of blanks one space, cut to [limit] characters with an ellipsis. */
    private fun oneLine(text: String, limit: Int): String {
        val line = text.map { if (it.isWhitespace() || it.isISOControl()) ' ' else it }.joinToString("")
            .split(' ').filter { it.isNotEmpty() }.joinToString(" ")
        if (line.codePointCount(0, line.length) <= limit) return line
        return line.substring(0, line.offsetByCodePoints(0, limit - 1)).trimEnd() + "…"
    }
}
