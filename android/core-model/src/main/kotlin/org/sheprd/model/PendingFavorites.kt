package org.sheprd.model

/**
 * Optimistic favorite toggles sent from this phone before the computer's next
 * `home` reflects them, so tapping the star responds at once and stays put
 * across in-flight snapshots and quick reversals until the computer confirms or
 * refuses the latest choice.
 *
 * Writes for the same key are serialized through a single per-key loop: rapid
 * taps update the latest desired state and coalesce rather than racing
 * concurrent HTTP requests.
 */
data class PendingFavorites<K>(
    private val entries: Map<K, Entry> = emptyMap(),
    private val nextToken: Long = 1L,
) {
    data class Request(
        val favorite: Boolean,
        val token: Long,
    )

    data class BeginResult<K>(
        val state: PendingFavorites<K>,
        val token: Long,
        val shouldStart: Boolean,
    )

    data class TakeResult<K>(
        val state: PendingFavorites<K>,
        val request: Request?,
    )

    data class StepResult<K>(
        val state: PendingFavorites<K>,
        val keepGoing: Boolean,
    )

    data class Entry(
        val favorite: Boolean,
        val token: Long,
        val sending: Boolean,
        val confirmed: Boolean = false,
        val coalesced: Boolean = false,
        val activeToken: Long? = null,
        val seenMatchingHome: Boolean = false,
    )

    /** Records a toggle of [key] to [favorite] and reports whether to start a per-key write loop. */
    fun begin(key: K, favorite: Boolean): BeginResult<K> {
        val existing = entries[key]
        val alreadySending = existing?.sending == true
        val token = nextToken
        val updated = copy(
            entries = entries + (
                key to Entry(
                    favorite = favorite,
                    token = token,
                    sending = true,
                    confirmed = false,
                    coalesced = existing?.coalesced ?: false,
                    activeToken = existing?.activeToken,
                    seenMatchingHome = false,
                )
            ),
            nextToken = token + 1L,
        )
        return BeginResult(state = updated, token = token, shouldStart = !alreadySending)
    }

    /** Claims the next unconfirmed request for the per-key write loop and resets per-request home tracking. */
    fun takeNext(key: K): TakeResult<K> {
        val entry = entries[key] ?: return TakeResult(this, request = null)
        if (!entry.sending || entry.confirmed) return TakeResult(this, request = null)
        val updated = entry.copy(activeToken = entry.token, seenMatchingHome = false)
        return TakeResult(
            state = copy(entries = entries + (key to updated)),
            request = Request(favorite = entry.favorite, token = entry.token),
        )
    }

    /**
     * Marks [token] accepted by the computer. [StepResult.keepGoing] is `true`
     * when a newer tap superseded [token] so the write loop sends the latest
     * desired state next.
     */
    fun complete(key: K, token: Long, matchesServer: Boolean): StepResult<K> {
        val entry = entries[key] ?: return StepResult(this, keepGoing = false)
        if (entry.token != token) {
            return StepResult(
                state = copy(
                    entries = entries + (
                        key to entry.copy(coalesced = true, activeToken = null, seenMatchingHome = false)
                    ),
                ),
                keepGoing = true,
            )
        }
        if (entry.seenMatchingHome || (!entry.coalesced && matchesServer)) {
            return StepResult(state = copy(entries = entries - key), keepGoing = false)
        }
        return StepResult(
            state = copy(
                entries = entries + (
                    key to entry.copy(sending = false, confirmed = true, activeToken = null)
                ),
            ),
            keepGoing = false,
        )
    }

    /**
     * Records that [token] failed. [StepResult.keepGoing] is `true` when a
     * newer tap superseded [token] so the stale failure is ignored; otherwise
     * the optimistic entry is reverted.
     */
    fun fail(key: K, token: Long): StepResult<K> {
        val entry = entries[key] ?: return StepResult(this, keepGoing = false)
        if (entry.token != token) {
            return StepResult(
                state = copy(entries = entries + (key to entry.copy(activeToken = null, seenMatchingHome = false))),
                keepGoing = true,
            )
        }
        return StepResult(state = copy(entries = entries - key), keepGoing = false)
    }

    /**
     * Tracks matching `home` snapshots seen while the latest write is active,
     * and drops pending toggles in [scope] once confirmed with no request in
     * flight and `home` shows that state, or once `home` no longer lists the pane.
     */
    fun settle(scope: (K) -> Boolean, serverState: (K) -> Boolean?): PendingFavorites<K> {
        if (entries.isEmpty()) return this
        var changed = false
        val next = LinkedHashMap<K, Entry>(entries.size)
        for ((key, entry) in entries) {
            if (!scope(key)) {
                next[key] = entry
                continue
            }
            val current = serverState(key)
            when {
                current == null -> changed = true
                entry.sending -> {
                    if (entry.activeToken == entry.token && current == entry.favorite && !entry.seenMatchingHome) {
                        next[key] = entry.copy(seenMatchingHome = true)
                        changed = true
                    } else {
                        next[key] = entry
                    }
                }
                entry.confirmed && current == entry.favorite -> changed = true
                else -> next[key] = entry
            }
        }
        return if (changed) copy(entries = next) else this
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
        ws.terminals.firstNotNullOfOrNull { it.agentFor(pane) }?.let { return it.favorite == true }
    }
    return null
}

/** Returns a copy of this [Home] with [pane]'s favorite flag set to [favorite] (for in-memory demo mode). */
fun Home.withFavorite(pane: String, favorite: Boolean): Home = copy(
    workspaces = workspaces.map { ws ->
        ws.copy(
            chats = ws.chats.map { c -> if (c.pane == pane) c.copy(favorite = favorite) else c },
            terminals = ws.terminals.map tab@{ t ->
                val agent = t.agentFor(pane) ?: return@tab t
                val updated = agent.copy(favorite = favorite)
                if (t.agent?.pane == pane) t.copy(agent = updated)
                else t.copy(panes = t.panes.map { if (it.pane == pane) it.copy(agent = updated) else it })
            },
        )
    },
)
