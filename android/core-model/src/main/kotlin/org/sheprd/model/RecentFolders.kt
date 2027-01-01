package org.sheprd.model

/** How many folders the project picker's Recent section lists. */
const val RECENT_FOLDER_LIMIT = 5

/**
 * The projects last worked in, the latest first: by their chats' and terminals' last activity, and
 * the last workspace made here: the later of the computer's and [made], the phone's own, as a
 * computer too old tells of none (matches iOS `Home.recentFolders`). A linked worktree counts for its repository's own checkout. Only folders [options] offers are listed.
 */
fun Home.recentFolders(
    options: NewOptions,
    made: RecentWorkspace? = null,
    limit: Int = RECENT_FOLDER_LIMIT,
): List<String> {
    val offered = options.folders
    val latest = mutableMapOf<String, Long>()
    fun note(folder: String?, ms: Long) {
        if (ms > 0 && folder != null && folder in offered) latest[folder] = maxOf(latest[folder] ?: 0, ms)
    }
    workspaces.forEach { note(projectFolder(it, offered), it.lastActivityMs) }
    listOfNotNull(recentWorkspace, made).maxByOrNull { it.updatedMs }?.let { last ->
        val workspace = workspaces.firstOrNull { it.cwd == last.folder }
        note(if (workspace == null) last.folder else projectFolder(workspace, offered), last.updatedMs)
    }
    return latest.entries
        .sortedWith(compareByDescending<Map.Entry<String, Long>> { it.value }.thenBy { it.key })
        .take(limit)
        .map { it.key }
}

/** The workspace's folder, or for a linked worktree its repository's own checkout; null when that is not offered. */
private fun Home.projectFolder(workspace: Home.Workspace, offered: List<String>): String? {
    val tree = workspace.worktree?.takeIf { it.linked } ?: return workspace.cwd
    workspaces.firstOrNull { it.worktree?.key == tree.key && it.worktree.linked == false }?.let { return it.cwd }
    // The key is the repository's Git folder. Another repository may share its name, so the name
    // alone never matches.
    val checkout = tree.key.removeSuffix("/.git")
    return checkout.takeIf { it != tree.key && it in offered }
}

/** When a chat or terminal agent in it last did something; 0 when unknown. */
internal val Home.Workspace.lastActivityMs: Long
    get() {
        var latest = 0L
        for (chat in chats) {
            latest = maxOf(latest, chat.summary?.turnStartedMs ?: 0L, chat.summary?.lastTurnEndedMs ?: 0L)
        }
        for (terminal in terminals) {
            latest = maxOf(latest, terminal.agent?.changedMs ?: 0L)
            for (pane in terminal.panes) latest = maxOf(latest, pane.agent?.changedMs ?: 0L)
        }
        return latest
    }
