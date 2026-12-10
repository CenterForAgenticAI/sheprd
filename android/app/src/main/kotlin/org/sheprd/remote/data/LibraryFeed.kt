package org.sheprd.remote.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.sheprd.model.LibraryAnswer
import org.sheprd.model.LibraryCursor
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryListing
import org.sheprd.model.LibraryMerge
import org.sheprd.model.LibraryQuery
import org.sheprd.model.LibraryShelf
import org.sheprd.model.LibraryTotal
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.net.UnauthorizedDeviceException

/** Where a [LibraryFeed] reads: the paired computers, and the pages the phone kept. */
internal interface LibrarySource {
    data class Computer(val device: String, val name: String, val reachable: Boolean)

    fun computers(): List<Computer>

    suspend fun page(device: String, query: LibraryQuery, before: LibraryCursor?, limit: Int): LibraryListing

    /** The first page of [kind] the phone kept from [device]. */
    suspend fun kept(device: String, kind: LibraryKind?): LibraryListing?

    suspend fun keep(device: String, kind: LibraryKind?, listing: LibraryListing)
}

/** One listing over every paired computer. */
data class LibraryFeedState(
    val query: LibraryQuery,
    val shelves: List<LibraryShelf> = emptyList(),
    /** The computers being asked for their first page. */
    val asking: Set<String> = emptySet(),
    val loadingMore: Boolean = false,
) {
    val entries: List<LibraryEntry> by lazy(LazyThreadSafetyMode.PUBLICATION) { LibraryMerge.entries(shelves) }
    val hasMore: Boolean get() = LibraryMerge.hasMore(shelves)

    /** Nothing to show yet, and an answer that may still bring something: a page can hold only kinds this build cannot show. */
    val opening: Boolean get() = entries.isEmpty() && (asking.isNotEmpty() || shelves.isEmpty() || hasMore)

    val unreachable: List<String> get() = shelves.filter { it.answer == LibraryAnswer.Unreachable }.map { it.name }

    /** Whether every computer's Sheprd predates the Library. */
    val allOutdated: Boolean get() = shelves.isNotEmpty() && shelves.all { it.answer == LibraryAnswer.Outdated }

    /** What a computer refused with, named by the computer. */
    val failure: String?
        get() = shelves.firstNotNullOfOrNull { shelf -> (shelf.answer as? LibraryAnswer.Failed)?.let { "${shelf.name}: ${it.message}" } }

    fun total(kind: LibraryKind): LibraryTotal? = LibraryMerge.total(shelves, kind)
}

/**
 * The items matching [query] on every paired computer, each paged with its
 * own cursor. It shows what the phone kept at once, then each computer's
 * answer as it comes. Requests outlive the screen that asked, so returning
 * to it never waits for one a closed screen cancelled.
 */
internal class LibraryFeed(
    query: LibraryQuery,
    private val source: LibrarySource,
    private val scope: CoroutineScope,
    private val pageSize: Int = PAGE,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val _state = MutableStateFlow(LibraryFeedState(query))
    val state: StateFlow<LibraryFeedState> = _state.asStateFlow()
    private val query: LibraryQuery get() = _state.value.query

    /** When each computer last answered. */
    private val answered = HashMap<String, Long>()

    /** Asks every reachable computer that did not just answer, or with [force] all of them. */
    fun refresh(force: Boolean = false) {
        val computers = source.computers()
        _state.update { st ->
            val known = st.shelves.associateBy { it.device }
            st.copy(
                shelves = computers.map { computer ->
                    val shelf = known[computer.device]?.copy(name = computer.name) ?: LibraryShelf(computer.device, computer.name)
                    when {
                        !computer.reachable -> shelf.copy(answer = LibraryAnswer.Unreachable)
                        shelf.answer == LibraryAnswer.Unreachable -> shelf.copy(answer = LibraryAnswer.Waiting)
                        else -> shelf
                    }
                },
            )
        }
        for (computer in computers) {
            val due = synchronized(answered) { answered[computer.device] }?.let { now() - it > FRESH_MS } ?: true
            val shelf = _state.value.shelves.firstOrNull { it.device == computer.device } ?: continue
            val empty = shelf.listing.items.isEmpty()
            if (!computer.reachable) {
                if (empty) scope.launch { seed(computer.device) }
                continue
            }
            if (!force && !due && shelf.answer == LibraryAnswer.Current) continue
            var started = false
            _state.update { st ->
                started = computer.device !in st.asking
                if (started) st.copy(asking = st.asking + computer.device) else st
            }
            if (started) scope.launch { ask(computer.device, seedFirst = empty && shelf.answer != LibraryAnswer.Current) }
        }
    }

    /** Reads the next page of the computers the list waits for. */
    fun loadMore() {
        var next = emptyList<LibraryShelf>()
        _state.update { st ->
            next = if (st.loadingMore) emptyList() else LibraryMerge.holdingBack(st.shelves)
            if (next.isEmpty()) st else st.copy(loadingMore = true)
        }
        if (next.isEmpty()) return
        scope.launch {
            try {
                for (shelf in next) {
                    val end = shelf.listing.end
                    val result = runCatching { source.page(shelf.device, query, end, pageSize) }
                    result.exceptionOrNull()?.let { if (it is CancellationException) throw it }
                    change(shelf.device) { current ->
                        // A refresh that started the list over meanwhile has its own next page.
                        if (current.listing.end != end) return@change current
                        result.fold({ current.extended(it) }, { current.copy(answer = answerFor(it)) })
                    }
                }
            } finally {
                _state.update { it.copy(loadingMore = false) }
            }
        }
    }

    private suspend fun ask(device: String, seedFirst: Boolean) {
        try {
            if (seedFirst) seed(device)
            val result = runCatching { source.page(device, query, null, pageSize) }
            result.exceptionOrNull()?.let { if (it is CancellationException) throw it }
            result.onSuccess { page ->
                synchronized(answered) { answered[device] = now() }
                change(device) { it.refreshed(page) }
                if (query.cacheable) source.keep(device, query.kind, page)
            }.onFailure { error ->
                val answer = answerFor(error)
                change(device) {
                    // What an older Sheprd is said to hold came from another time.
                    if (answer == LibraryAnswer.Outdated) LibraryShelf(device, it.name, answer) else it.copy(answer = answer)
                }
            }
        } finally {
            _state.update { it.copy(asking = it.asking - device) }
        }
    }

    /** Shows what the phone kept of [device] that matches, until the computer answers. */
    private suspend fun seed(device: String) {
        val kept = source.kept(device, query.kind) ?: (if (query.kind != null) source.kept(device, null) else null) ?: return
        change(device) { shelf ->
            if (shelf.listing.items.isNotEmpty() || shelf.answer == LibraryAnswer.Current) return@change shelf
            shelf.copy(listing = kept.copy(items = kept.items.filter(query::matches), more = false, end = null), seeded = true)
        }
    }

    private fun change(device: String, transform: (LibraryShelf) -> LibraryShelf) {
        _state.update { st -> st.copy(shelves = st.shelves.map { if (it.device == device) transform(it) else it }) }
    }

    companion object {
        const val PAGE = 60

        /** How long an answer stands when a screen shows the feed again. */
        private const val FRESH_MS = 20_000L

        fun answerFor(error: Throwable): LibraryAnswer = when {
            error is RemoteStatusException && error.statusCode == 404 -> LibraryAnswer.Outdated
            error is RemoteStatusException || error is UnauthorizedDeviceException ->
                LibraryAnswer.Failed(error.message ?: "The Library could not be read")
            else -> LibraryAnswer.Unreachable
        }
    }
}
