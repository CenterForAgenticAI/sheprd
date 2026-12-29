package org.sheprd.model

/** Whether a search for [query] finds this chat: by its words, its place, or a pull request, its branch's or one its update names. */
fun ChatItem.matchesSearch(query: String): Boolean {
    val q = query.trim().lowercase()
    return q.isEmpty() ||
        q in chat.title.lowercase() ||
        q in workspace.label.lowercase() ||
        q in computer.name.lowercase() ||
        q in chat.summary?.lastText.orEmpty().lowercase() ||
        RowText.update(this)?.namesPullRequest(q) == true ||
        workspace.branchMatches(q)
}

/** Whether a search for [query] finds this terminal's agent, as [ChatItem.matchesSearch]. */
fun TerminalItem.matchesSearch(query: String): Boolean {
    val q = query.trim().lowercase()
    return q.isEmpty() ||
        q in title.lowercase() ||
        q in workspace.label.lowercase() ||
        q in computer.name.lowercase() ||
        q in agent?.preview.orEmpty().lowercase() ||
        workspace.branchMatches(q)
}

/** Whether [query] is in the branch's name, or starts its pull request's number: `2206` or `#2206`. */
fun Home.Workspace.branchMatches(query: String): Boolean {
    val q = query.trim().lowercase()
    if (q.isEmpty()) return false
    if (q in branch.orEmpty().lowercase()) return true
    val digits = q.removePrefix("#")
    return digits.isNotEmpty() && pullRequest?.number?.toString()?.startsWith(digits) == true
}

/**
 * Whether the update names a pull request whose number starts with [query]: `2206` or `#2206`.
 * Only after a `#`: `15` is not in `#7 · 2 of 15 checks failed`.
 */
private fun UpdateDigest.namesPullRequest(query: String): Boolean {
    val digits = query.removePrefix("#")
    if (kind != "pull_requests" || digits.isEmpty() || !digits.all { it in '0'..'9' }) return false
    return text.split('#').drop(1).any { it.startsWith(digits) }
}
