package org.sheprd.model

/**
 * How this phone's text shortcuts and every paired computer's copy come together,
 * as iOS's `ShortcutSync` does. Each computer's daemon keeps a copy and says in its
 * home when that copy was last edited (`shortcuts_ms`). The latest edit wins, whole:
 * a newer copy on a computer is fetched and kept here, and the copy kept here is
 * offered to each online computer holding an older one, so all of them converge.
 *
 * A computer's home arrives every few seconds, so each computer is acted on once per
 * pair of its reported edit time and the copy kept here: a fetch or offer that failed
 * is tried again once the computer goes away and comes back ([offline]), or when
 * either side changes. Not thread-safe; callers serialize access.
 */
class ShortcutSync(local: TextShortcuts) {
    /** What the app does for a computer. */
    sealed interface Action {
        val device: String

        /** `GET /api/v2/shortcuts`, then [fetched] or [fetchFailed]. */
        data class Fetch(override val device: String) : Action

        /** `PUT /api/v2/shortcuts` with [copy], then [answered]. */
        data class Offer(val copy: TextShortcuts, override val device: String) : Action
    }

    private data class Settled(val reported: Long, val local: TextShortcuts)

    /** The copy kept here, which the composer and settings show. */
    var local: TextShortcuts = local
        private set

    /** The edit time each online computer last reported. */
    private val reported = HashMap<String, Long>()

    /** The last copy each computer sent, so a copy it already holds is not fetched or offered again. */
    private val known = HashMap<String, TextShortcuts>()
    private val settled = HashMap<String, Settled>()

    /** The edit time here when a fetch from each computer was asked for; one fetch per computer at a time. */
    private val fetching = HashMap<String, Long>()

    /** Computers proven to strip `uses`/`pinned`/`sort`; cleared when they go offline. */
    private val dropsMetadata = HashSet<String>()

    /**
     * The person edited the list here: it is stamped [now], later than any edit kept
     * here even if the clock went back, and offered to every online computer.
     */
    fun edit(shortcuts: List<TextShortcut>, sort: ShortcutSort = local.sort, now: Long): List<Action> {
        val edited = TextShortcuts(shortcuts, maxOf(now, saturatingNext(local.updatedMs)), sort).bounded()
        if (edited.sameContent(local)) return emptyList()
        local = edited
        return actions()
    }

    /**
     * A computer's home reported [updatedMs] at [now]; `null` is a computer too old to
     * keep shortcuts, and an implausible time is ignored.
     */
    fun home(updatedMs: Long?, device: String, now: Long): List<Action> {
        if (updatedMs == null) {
            offline(device)
            return emptyList()
        }
        if (!isPlausible(updatedMs, now)) return emptyList()
        reported[device] = updatedMs
        return actions()
    }

    /**
     * What a computer answered `GET` with at [now]. A copy that changed since the
     * computer's last one, while nothing was edited here, is an edit made there however
     * its clock runs: it is kept, stamped after the copy here, and offered on.
     */
    fun fetched(fetchedCopy: TextShortcuts, device: String, now: Long): List<Action> {
        val base = fetching.remove(device)
        if (!isPlausible(fetchedCopy.updatedMs, now)) return emptyList()
        val copy = fetchedCopy.bounded()
        if (copy.hasMetadata) dropsMetadata.remove(device)
        val previous = known[device]
        heard(copy, device)
        if (previous != null && previous != copy && !matches(copy, local, device) &&
            base == local.updatedMs && copy.updatedMs <= local.updatedMs
        ) {
            local = TextShortcuts(
                copy.shortcuts,
                maxOf(copy.updatedMs, saturatingNext(local.updatedMs)),
                copy.sort,
            ).bounded()
        }
        return actions()
    }

    /**
     * What stood after [offered] reached a computer, answered at [now]. The time here
     * is never lowered to the computer's, so an answer still on its way cannot undo a
     * save made since.
     */
    fun answered(answer: TextShortcuts, offered: TextShortcuts, device: String, now: Long): List<Action> {
        if (!isPlausible(answer.updatedMs, now)) return emptyList()
        val copy = answer.bounded()
        val offer = offered.bounded()
        if (copy.hasMetadata) {
            dropsMetadata.remove(device)
        } else if (copy.updatedMs <= offer.updatedMs && offer.hasMetadata && TextShortcuts.sameOrStripped(copy, offer)) {
            dropsMetadata.add(device)
        }
        heard(copy, device)
        return actions()
    }

    /** A fetch from [device] failed; the same fetch is asked again once it reports news or comes back. */
    fun fetchFailed(device: String): List<Action> {
        fetching.remove(device)
        return actions()
    }

    /** The computer went away or was forgotten: whatever it reports next is news. */
    fun offline(device: String) {
        reported.remove(device)
        known.remove(device)
        settled.remove(device)
        fetching.remove(device)
        dropsMetadata.remove(device)
    }

    private fun heard(copy: TextShortcuts, device: String) {
        known[device] = copy
        reported[device] = copy.updatedMs
        val winner = known.entries
            .filter { reported[it.key] == it.value.updatedMs }
            .maxByOrNull { it.value.updatedMs } ?: return
        val newest = winner.value
        if (newest.updatedMs <= local.updatedMs) return
        local = if (winner.key in dropsMetadata && !newest.sameContent(local) && TextShortcuts.sameOrStripped(newest, local)) {
            // An older daemon stripped metadata; raise the stamp but keep uses, pins, and sort.
            local.copy(updatedMs = newest.updatedMs)
        } else {
            newest
        }
    }

    private fun matches(remote: TextShortcuts, local: TextShortcuts, device: String): Boolean =
        remote.sameContent(local) || (device in dropsMetadata && TextShortcuts.sameOrStripped(remote, local))

    private fun actions(): List<Action> {
        val actions = ArrayList<Action>()
        for ((device, updatedMs) in reported.entries.sortedBy { it.key }) {
            if (device in fetching) continue
            val now = Settled(updatedMs, local)
            if (settled[device] == now) continue
            settled[device] = now
            val copy = known[device]
            if (copy != null && copy.updatedMs == updatedMs) {
                if (!matches(copy, local, device) && updatedMs < local.updatedMs) {
                    actions += Action.Offer(local, device)
                }
            } else if (copy != null || updatedMs > local.updatedMs) {
                fetching[device] = local.updatedMs
                actions += Action.Fetch(device)
            } else if (updatedMs < local.updatedMs) {
                actions += Action.Offer(local, device)
            }
        }
        return actions
    }

    companion object {
        /** How far past this phone's clock a computer's edit time may be. */
        const val MAX_AHEAD_MS: Long = 24L * 60 * 60 * 1000

        /** Whether a computer's edit time can be believed at [now]. */
        fun isPlausible(updatedMs: Long, now: Long): Boolean {
            if (updatedMs < 0) return false
            val latest = now + MAX_AHEAD_MS
            return latest < now || updatedMs <= latest
        }

        private fun saturatingNext(ms: Long): Long = if (ms == Long.MAX_VALUE) Long.MAX_VALUE else ms + 1
    }
}
