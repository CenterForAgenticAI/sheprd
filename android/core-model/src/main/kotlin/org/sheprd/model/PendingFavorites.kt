package org.sheprd.model

/**
 * Optimistic favorite toggles sent from this phone before the computer's next
 * `home` reflects them, so tapping the star responds at once and stays put
 * across in-flight snapshots until the computer confirms or refuses the change.
 */
data class PendingFavorites<K>(
    private val entries: Map<K, Entry> = emptyMap(),
    private val nextToken: Long = 1L,
) {
    data class Entry(
        val favorite: Boolean,
        val token: Long,
        val confirmed: Boolean = false,
    )

    /** Records a toggle of [key] to [favorite] and returns the updated state and its token. */
    fun begin(key: K, favorite: Boolean): Pair<PendingFavorites<K>, Long> {
        val token = nextToken
        val updated = copy(
            entries = entries + (key to Entry(favorite = favorite, token = token)),
            nextToken = token + 1L,
        )
        return updated to token
    }

    /** Reverts the toggle for [token] on error; leaves a newer tap alone. */
    fun fail(key: K, token: Long): PendingFavorites<K> {
        if (entries[key]?.token != token) return this
        return copy(entries = entries - key)
    }

    /** Marks the toggle accepted, dropping it immediately if the server already matches. */
    fun confirm(key: K, token: Long, matchesServer: Boolean): PendingFavorites<K> {
        val entry = entries[key] ?: return this
        if (entry.token != token) return this
        return if (matchesServer) copy(entries = entries - key)
        else copy(entries = entries + (key to entry.copy(confirmed = true)))
    }

    /** Drops pending toggles in [scope] once the computer's latest home matches or removes the pane. */
    fun settle(scope: (K) -> Boolean, serverState: (K) -> Boolean?): PendingFavorites<K> {
        if (entries.isEmpty()) return this
        val remaining = entries.filterNot { (key, entry) ->
            if (!scope(key)) false
            else {
                val current = serverState(key)
                current == null || current == entry.favorite
            }
        }
        return if (remaining.size == entries.size) this else copy(entries = remaining)
    }

    /** The favorite state to show for [key]: the pending toggle if any, else [server]. */
    fun favorite(key: K, server: Boolean): Boolean = entries[key]?.favorite ?: server

    /** Drops every key [gone] matches, as forgetting a computer does. */
    fun forget(gone: (K) -> Boolean): PendingFavorites<K> {
        if (entries.isEmpty()) return this
        val remaining = entries.filterKeys { !gone(it) }
        return if (remaining.size == entries.size) this else copy(entries = remaining)
    }
}

/** Whether [pane] is currently starred in this [Home], or `null` if [pane] is not listed. */
fun Home.favoriteState(pane: String): Boolean? {
    for (ws in workspaces) {
        ws.chats.firstOrNull { it.pane == pane }?.let { return it.favorite == true }
        ws.terminals.firstOrNull { it.agent?.pane == pane }?.let { return it.agent?.favorite == true }
    }
    return null
}

/** Returns a copy of this [Home] with [pane]'s favorite flag set to [favorite] (for in-memory demo mode). */
fun Home.withFavorite(pane: String, favorite: Boolean): Home = copy(
    workspaces = workspaces.map { ws ->
        ws.copy(
            chats = ws.chats.map { c -> if (c.pane == pane) c.copy(favorite = favorite) else c },
            terminals = ws.terminals.map { t ->
                if (t.agent?.pane == pane) t.copy(agent = t.agent.copy(favorite = favorite)) else t
            },
        )
    },
)
