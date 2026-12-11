package org.sheprd.remote.ui.library

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.delay
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryQuery
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.LibraryFeedState
import org.sheprd.remote.data.MachineLinkState

/** A listing as a screen shows it: what the computers gave, narrowed at once by words they have not answered for. */
internal class LibraryShown(
    val state: LibraryFeedState,
    val entries: List<LibraryEntry>,
    /** Whether the computers are still to be asked for what was just typed. */
    val settling: Boolean,
    val refresh: () -> Unit,
    val loadMore: () -> Unit,
) {
    val working: Boolean get() = settling || state.asking.isNotEmpty()
    val opening: Boolean get() = entries.isEmpty() && (settling || state.opening)
}

/**
 * The listing for [query], asked again as computers come and go. Typing
 * narrows what is already shown in the same frame and asks the computers
 * once it pauses.
 */
@Composable
internal fun rememberLibrary(fleet: FleetController, query: LibraryQuery): LibraryShown {
    var asked by remember { mutableStateOf(query) }
    // Only typing waits; another kind or filter is asked for at once.
    val current = if (asked.copy(words = "") == query.copy(words = "")) asked else query
    LaunchedEffect(query) {
        if (asked.copy(words = "") == query.copy(words = "") && asked.words != query.words) delay(TYPING_PAUSE_MS)
        asked = query
    }
    val feed = remember(current, fleet) { fleet.library.feed(current) }
    val state by feed.state.collectAsState()
    val fleetState by fleet.state.collectAsState()
    val reachable = remember(fleetState.machines) {
        fleetState.machines.filter { it.status != MachineLinkState.OFFLINE }.mapTo(HashSet()) { it.computer.device }
    }
    LaunchedEffect(feed, reachable) { feed.refresh() }
    val settling = current != query
    val entries = remember(state, query, settling) { if (settling) state.entries.filter { query.matches(it.item) } else state.entries }
    return LibraryShown(state, entries, settling, refresh = { feed.refresh(force = true) }, loadMore = feed::loadMore)
}

private const val TYPING_PAUSE_MS = 250L
