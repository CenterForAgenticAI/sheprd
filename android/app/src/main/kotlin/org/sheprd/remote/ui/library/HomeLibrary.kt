package org.sheprd.remote.ui.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.serialization.builtins.nullable
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryQuery
import org.sheprd.model.LibraryText
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.jsonSaver
import org.sheprd.remote.ui.design.LibraryCard
import org.sheprd.remote.ui.design.LibraryRow
import org.sheprd.remote.ui.design.LibraryTile
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

/** How many of the newest pictures and links Home's search shows. */
private const val RECENT_MEDIA = 10
private const val RECENT_LINKS = 4

/** How many items Home's search lists under the agents. */
private const val FOUND = 5

/** What Home's search shows before anything is typed: the Library by kind, and its newest pictures and links. */
@Composable
internal fun LibraryBrowse(
    fleet: FleetController,
    onOpenLibrary: (LibraryQuery) -> Unit,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
) {
    val media = rememberLibrary(fleet, LibraryQuery(kind = LibraryKind.MEDIA))
    val links = rememberLibrary(fleet, LibraryQuery(kind = LibraryKind.LINK))
    var opened by rememberSaveable(stateSaver = jsonSaver(LibraryEntry.serializer().nullable)) { mutableStateOf<LibraryEntry?>(null) }
    LibraryBrowseContent(media, links, onOpenLibrary, onOpen = { opened = it }, preview = { rememberLibraryPreview(it, fleet.library.files) })
    opened?.let { entry ->
        LibraryViewer(entry, media.entries, fleet, onOpenChat = { it.open(onOpenChat, onOpenTerm) }, onDismiss = { opened = null })
    }
}

@Composable
internal fun LibraryBrowseContent(
    media: LibraryShown,
    links: LibraryShown,
    onOpenLibrary: (LibraryQuery) -> Unit,
    onOpen: (LibraryEntry) -> Unit,
    preview: LibraryPreviewSource,
) {
    val time = rememberSentWhen()
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = Tokens.Space.m, bottom = Tokens.Space.xxxl + LocalTabChrome.current.bottomInset),
    ) {
        item(key = "tiles") {
            Column(Modifier.padding(horizontal = Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                LibraryKind.entries.chunked(2).forEach { pair ->
                    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                        pair.forEach { kind ->
                            LibraryTile(
                                kind,
                                (media.state.total(kind) ?: links.state.total(kind))?.label,
                                onClick = { onOpenLibrary(LibraryQuery(kind = kind)) },
                                Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
        val nothing = media.entries.isEmpty() && links.entries.isEmpty()
        when {
            nothing && (media.opening || links.opening) -> item(key = "opening") { LibraryWaiting("Reading the Library…") }
            nothing -> item(key = "empty") {
                val said = LibraryWords.empty(media.state, LibraryQuery())
                Column(Modifier.padding(Tokens.Space.xxl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                    Text(said.title, style = MaterialTheme.typography.titleSmall)
                    Text(said.message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            else -> LibraryText.unreachable(media.state.unreachable)?.let { said ->
                item(key = "missing") { Column(Modifier.padding(horizontal = Tokens.Space.xl)) { LibraryNotice(said) } }
            }
        }
        if (media.entries.isNotEmpty()) {
            item(key = "media") {
                LibraryHeading("Recent media", "See all media", Modifier.padding(start = Tokens.Space.xl, end = Tokens.Space.xs)) {
                    onOpenLibrary(LibraryQuery(kind = LibraryKind.MEDIA))
                }
                LazyRow(contentPadding = PaddingValues(horizontal = Tokens.Space.xl), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    items(media.entries.take(RECENT_MEDIA), key = { it.id }) { entry ->
                        LibraryCard(entry.item, preview(entry), time(entry.item.at), onClick = { onOpen(entry) }, strip = true)
                    }
                }
            }
        }
        if (links.entries.isNotEmpty()) {
            item(key = "links") {
                LibraryHeading("Recent links", "See all links", Modifier.padding(start = Tokens.Space.xl, end = Tokens.Space.xs)) {
                    onOpenLibrary(LibraryQuery(kind = LibraryKind.LINK))
                }
            }
            libraryRows(links.entries.take(RECENT_LINKS), time, preview, onOpen, Modifier.padding(horizontal = Tokens.Space.xl))
        }
    }
}

/** What the Library has for Home's search words, under the agents that match. */
internal class LibraryFound(val shown: LibraryShown, val words: String, val time: (Long) -> String, val preview: LibraryPreviewSource) {
    val any: Boolean get() = shown.entries.isNotEmpty()
}

/** The Library's answer for [words], null while there are none. The item a tap opens shows over the screen. */
@Composable
internal fun rememberLibraryFound(fleet: FleetController, words: String): LibraryFound? {
    if (words.isBlank()) return null
    return LibraryFound(
        rememberLibrary(fleet, LibraryQuery(words = words.trim())),
        words.trim(),
        rememberSentWhen(),
        preview = { rememberLibraryPreview(it, fleet.library.files) },
    )
}

/** The found items' section of Home's list; nothing when the Library has none. */
internal fun LazyListScope.libraryFound(found: LibraryFound, onOpenLibrary: (LibraryQuery) -> Unit, onOpen: (LibraryEntry) -> Unit) {
    if (!found.any) {
        if (found.shown.opening) item(key = "library-opening", contentType = "library_opening") { LibraryWaiting("Searching the Library…") }
        return
    }
    item(key = "library-header", contentType = "library_header") {
        LibraryHeading("In the Library", "See all found in the Library") { onOpenLibrary(LibraryQuery(words = found.words)) }
    }
    libraryRows(found.shown.entries.take(FOUND), found.time, found.preview, onOpen)
}

private fun LazyListScope.libraryRows(
    entries: List<LibraryEntry>,
    time: (Long) -> String,
    preview: LibraryPreviewSource,
    onOpen: (LibraryEntry) -> Unit,
    modifier: Modifier = Modifier,
) = itemsIndexed(entries, key = { _, it -> "library:${it.id}" }, contentType = { _, _ -> "library_row" }) { index, entry ->
    LibraryRow(
        entry.item,
        preview(entry),
        time(entry.item.at),
        settingsPositionFor(index, entries.size),
        onClick = { onOpen(entry) },
        modifier.padding(bottom = Tokens.Space.xxs),
    )
}

@Composable
private fun LibraryHeading(title: String, spokenAction: String, modifier: Modifier = Modifier, onSeeAll: () -> Unit) {
    Row(modifier.fillMaxWidth().padding(top = Tokens.Space.l), verticalAlignment = Alignment.CenterVertically) {
        Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f).semantics { heading() })
        TextButton(onClick = onSeeAll, modifier = Modifier.semantics { contentDescription = spokenAction }) { Text("See all") }
    }
}

@Composable
private fun LibraryWaiting(text: String) {
    Row(
        Modifier.fillMaxWidth().padding(Tokens.Space.xxl),
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CircularProgressIndicator(Modifier.size(Tokens.Icon.md), strokeWidth = 2.dp)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
