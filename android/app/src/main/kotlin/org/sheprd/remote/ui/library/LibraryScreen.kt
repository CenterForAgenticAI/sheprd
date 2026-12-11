package org.sheprd.remote.ui.library

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import kotlinx.serialization.builtins.nullable
import org.sheprd.model.LibraryDay
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryMerge
import org.sheprd.model.LibraryQuery
import org.sheprd.model.LibraryText
import org.sheprd.model.PaneKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.LibraryController
import org.sheprd.remote.ui.components.jsonSaver
import org.sheprd.remote.ui.design.EmptyState
import org.sheprd.remote.ui.design.LibraryCard
import org.sheprd.remote.ui.design.LibraryRow
import org.sheprd.remote.ui.design.SearchField
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

/** Everything sent and received in the chats of every paired computer, newest first. */
@Composable
fun LibraryScreen(
    fleet: FleetController,
    initial: LibraryQuery,
    onBack: () -> Unit,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
) {
    var query by rememberSaveable(stateSaver = jsonSaver(LibraryQuery.serializer())) { mutableStateOf(initial) }
    var opened by rememberSaveable(stateSaver = jsonSaver(LibraryEntry.serializer().nullable)) { mutableStateOf<LibraryEntry?>(null) }
    var purging by rememberSaveable { mutableStateOf(false) }
    val library = rememberLibrary(fleet, query)

    LibraryContent(
        library = library,
        query = query,
        onQuery = { query = it },
        onBack = onBack,
        onOpen = { opened = it },
        onPurge = { purging = true },
        preview = { rememberLibraryPreview(it, fleet.library.files) },
    )

    opened?.let { entry ->
        LibraryViewer(entry, library.entries, fleet, onOpenChat = { it.open(onOpenChat, onOpenTerm) }, onDismiss = { opened = null })
    }
    if (purging) LibraryPurgeDialog(fleet.library, onDismiss = { purging = false })
}

internal fun LibraryController.OpenChat.open(onOpenChat: (PaneKey, String) -> Unit, onOpenTerm: (PaneKey, String) -> Unit) =
    if (terminal) onOpenTerm(key, title) else onOpenChat(key, title)

/** The Library's bar, kinds, and list, apart from where its items come from. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LibraryContent(
    library: LibraryShown,
    query: LibraryQuery,
    onQuery: (LibraryQuery) -> Unit,
    onBack: () -> Unit,
    onOpen: (LibraryEntry) -> Unit,
    onPurge: () -> Unit,
    preview: LibraryPreviewSource,
) {
    var searching by rememberSaveable { mutableStateOf(query.words.isNotEmpty()) }
    var pulled by remember { mutableStateOf(false) }
    if (library.state.asking.isEmpty() && pulled) pulled = false
    fun closeSearch() {
        searching = false
        onQuery(query.copy(words = ""))
    }
    BackHandler(enabled = searching) { closeSearch() }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = {
                if (searching) {
                    val focus = remember { FocusRequester() }
                    LaunchedEffect(Unit) { if (query.words.isEmpty()) focus.requestFocus() }
                    // The bar's own title style is too large for a field.
                    ProvideTextStyle(MaterialTheme.typography.bodyLarge) {
                        SearchField(query.words, { onQuery(query.copy(words = it)) }, "Search", Modifier.focusRequester(focus))
                    }
                } else {
                    Text("Library")
                }
            },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back") } },
            actions = {
                if (searching) {
                    IconButton(onClick = ::closeSearch) { Icon(Icons.Rounded.Close, contentDescription = "Close search") }
                } else {
                    IconButton(onClick = { searching = true }) { Icon(Icons.Rounded.Search, contentDescription = "Search the Library") }
                }
                LibraryFilterButton(library.state.shelves, query, onQuery)
                if (!searching) LibraryMenu(onPurge)
            },
        )
        LibraryKinds(query.kind) { onQuery(query.copy(kind = it)) }
        LibraryFilterChips(library.state.shelves, query, onQuery)
        // Shows with the list in place; an empty list says it is loading itself.
        Box(Modifier.fillMaxWidth().height(2.dp)) {
            if (library.working && !library.opening && !pulled) LinearProgressIndicator(Modifier.fillMaxWidth().height(2.dp))
        }
        PullToRefreshBox(
            isRefreshing = pulled,
            onRefresh = {
                pulled = true
                library.refresh()
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
        ) {
            LibraryList(library, query, onQuery, onOpen, preview)
        }
    }
}

/** Reads an item's preview where it is drawn. */
internal typealias LibraryPreviewSource = @Composable (LibraryEntry) -> ImageBitmap?

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LibraryKinds(selected: LibraryKind?, onSelect: (LibraryKind?) -> Unit) {
    val kinds = listOf(null) + LibraryKind.entries
    val label = { kind: LibraryKind? -> kind?.label ?: "All" }
    val style = MaterialTheme.typography.labelLarge
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val widest = kinds.maxOf { measurer.measure(label(it), style).size.width }
        // Every kind shows at once where they fit; larger text scrolls instead of being cut.
        val fits = with(LocalDensity.current) { widest.toDp() } + Tokens.Space.m <= maxWidth / kinds.size
        val tabs: @Composable () -> Unit = {
            kinds.forEach { kind ->
                Tab(
                    selected = kind == selected,
                    onClick = { onSelect(kind) },
                    unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.height(Tokens.Size.tapTargetAndroid),
                ) { Text(label(kind), style = style, maxLines = 1) }
            }
        }
        if (fits) PrimaryTabRow(selectedTabIndex = kinds.indexOf(selected), tabs = tabs)
        else PrimaryScrollableTabRow(selectedTabIndex = kinds.indexOf(selected), edgePadding = Tokens.Space.m, tabs = tabs)
    }
}

@Composable
private fun LibraryMenu(onPurge: () -> Unit) {
    var shown by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { shown = true }) { Icon(Icons.Rounded.MoreVert, contentDescription = "More") }
        DropdownMenu(expanded = shown, onDismissRequest = { shown = false }) {
            DropdownMenuItem(
                text = { Text("Purge Old Files…") },
                leadingIcon = { Icon(Icons.Rounded.DeleteSweep, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md)) },
                onClick = {
                    shown = false
                    onPurge()
                },
            )
        }
    }
}

@Composable
private fun LibraryList(
    library: LibraryShown,
    query: LibraryQuery,
    onQuery: (LibraryQuery) -> Unit,
    onOpen: (LibraryEntry) -> Unit,
    preview: LibraryPreviewSource,
) {
    val state = library.state
    val grid = rememberLazyGridState()
    // Another kind or filter starts at the top; coming back to the screen does not.
    var listed by rememberSaveable(stateSaver = jsonSaver(LibraryQuery.serializer())) { mutableStateOf(query) }
    LaunchedEffect(query) {
        if (listed != query) {
            listed = query
            grid.scrollToItem(0)
        }
    }
    val nearEnd by remember(grid) {
        derivedStateOf { (grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= grid.layoutInfo.totalItemsCount - AHEAD }
    }
    LaunchedEffect(nearEnd, state.shelves, state.loadingMore, library.settling) {
        if (nearEnd && state.hasMore && !state.loadingMore && !library.settling) library.loadMore()
    }
    val days = remember(library.entries) { LibraryMerge.days(library.entries, System.currentTimeMillis()) }
    val time = rememberSentTime()

    LazyVerticalGrid(
        // Two pictures across a phone, more where there is room.
        columns = GridCells.Adaptive(minSize = 152.dp),
        state = grid,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = Tokens.Space.xl, end = Tokens.Space.xl, top = Tokens.Space.xs, bottom = Tokens.Space.xxxl),
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        when {
            library.opening -> full("opening") { LibraryOpening(library) }
            library.entries.isEmpty() -> full("empty") { LibraryEmpty(library, query, onQuery) }
            else -> {
                (LibraryText.unreachable(state.unreachable) ?: state.failure)?.let { said -> full("missing") { LibraryNotice(said) } }
                days.forEach { day -> libraryDay(day, query.kind == LibraryKind.MEDIA || query.kind == LibraryKind.MOCKUP, time, onOpen, preview) }
                if (state.loadingMore) {
                    full("more") {
                        Box(Modifier.fillMaxWidth().padding(Tokens.Space.xl), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator(Modifier.size(Tokens.Icon.lg), strokeWidth = 2.dp)
                        }
                    }
                }
            }
        }
    }
}

private fun LazyGridScope.full(key: String, content: @Composable () -> Unit) =
    item(key = key, span = { GridItemSpan(maxLineSpan) }, contentType = key) { content() }

private fun LazyGridScope.libraryDay(
    day: LibraryDay,
    asCards: Boolean,
    time: (Long) -> String,
    onOpen: (LibraryEntry) -> Unit,
    preview: LibraryPreviewSource,
) {
    item(key = "day:${day.title}", span = { GridItemSpan(maxLineSpan) }, contentType = "day") {
        Text(
            day.title,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = Tokens.Space.xs, top = Tokens.Space.xl, bottom = Tokens.Space.m).semantics { heading() },
        )
    }
    if (asCards) {
        items(day.entries, key = { it.id }, contentType = { "card" }) { entry ->
            LibraryCard(entry.item, preview(entry), time(entry.item.at), onClick = { onOpen(entry) }, Modifier.padding(bottom = Tokens.Space.l))
        }
    } else {
        itemsIndexed(day.entries, key = { _, it -> it.id }, span = { _, _ -> GridItemSpan(maxLineSpan) }, contentType = { _, _ -> "row" }) { index, entry ->
            LibraryRow(
                entry.item,
                preview(entry),
                time(entry.item.at),
                settingsPositionFor(index, day.entries.size),
                onClick = { onOpen(entry) },
                Modifier.padding(bottom = Tokens.Space.xxs),
            )
        }
    }
}

@Composable
internal fun LibraryNotice(text: String) {
    Row(
        Modifier.fillMaxWidth().padding(top = Tokens.Space.l, start = Tokens.Space.xs, end = Tokens.Space.xs),
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Rounded.CloudOff, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Tokens.Icon.md))
        Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Says which computers are being read, as one may take a while to reach. */
@Composable
private fun LibraryOpening(library: LibraryShown) {
    val asking = library.state.shelves.filter { it.device in library.state.asking }.map { it.name }
    Column(
        Modifier.fillMaxWidth().padding(top = 96.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        CircularProgressIndicator(Modifier.size(Tokens.Icon.xl), strokeWidth = 3.dp)
        Text(
            if (asking.isEmpty()) "Reading the Library…" else "Reading ${LibraryWords.names(asking)}…",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun LibraryEmpty(library: LibraryShown, query: LibraryQuery, onQuery: (LibraryQuery) -> Unit) {
    val said = LibraryWords.empty(library.state, query)
    EmptyState(
        icon = if (said.clears) Icons.Rounded.SearchOff else Icons.Rounded.PhotoLibrary,
        title = said.title,
        message = said.message,
        modifier = Modifier.padding(top = 48.dp),
        actionLabel = if (said.clears) "Show Everything" else "Try Again",
        onAction = if (said.clears) ({ onQuery(LibraryQuery(kind = query.kind)) }) else library.refresh,
    )
}

/** How many items before the end the next page is asked for. */
private const val AHEAD = 12
