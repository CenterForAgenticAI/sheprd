package org.sheprd.remote.ui.library

import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryQuery
import org.sheprd.model.formatByteSize
import org.sheprd.remote.data.LibraryFeedState
import org.sheprd.remote.data.LibraryFile

/** What the Library's screens say; pure, so tests read it. */
internal object LibraryWords {
    /** Why an item's file cannot be had, or null when it is here. */
    fun problem(item: LibraryItem, file: LibraryFile): String? {
        val host = item.host.label.ifBlank { "its computer" }
        return when (file) {
            is LibraryFile.Ready -> null
            LibraryFile.Purged -> "File purged"
            LibraryFile.Elsewhere -> "The file is on $host, which isn't paired with this phone."
            LibraryFile.Unreachable -> "Can't reach $host. Try again when it is online."
            is LibraryFile.Failed -> file.message
        }
    }

    /** A download's step, with how far it is once that is known. */
    fun progress(read: Long, total: Long): String = when {
        total > 0 -> "Downloading ${formatByteSize(read)} of ${formatByteSize(total)}…"
        read > 0 -> "Downloading ${formatByteSize(read)}…"
        else -> "Downloading…"
    }

    data class Empty(val title: String, val message: String, val clears: Boolean = false)

    /** What an empty list says, and whether clearing the search and filter may fill it. */
    fun empty(state: LibraryFeedState, query: LibraryQuery): Empty = when {
        state.allOutdated -> Empty("Update your computers", "The Library needs a newer Sheprd on ${names(state.shelves.map { it.name })}.")
        query.filtered || query.words.isNotBlank() -> Empty("Nothing matches", "Try other words, or clear the filter.", clears = true)
        state.unreachable.isNotEmpty() && state.unreachable.size == state.shelves.size ->
            Empty("No computer can be reached", "The Library shows what was sent in chats once a paired computer is online.")
        state.failure != null -> Empty("The Library can't be read", state.failure.orEmpty())
        else -> when (query.kind) {
            null -> Empty("Nothing here yet", "Pictures, live pages, files, and links sent in chats show here.")
            LibraryKind.MEDIA -> Empty("No media yet", "Pictures and videos sent in chats show here.")
            LibraryKind.MOCKUP -> Empty("No mockups yet", "Live pages your agents make show here.")
            LibraryKind.FILE -> Empty("No files yet", "Files sent in chats show here.")
            LibraryKind.LINK -> Empty("No links yet", "Links sent in chats show here.")
        }
    }

    fun names(names: List<String>): String =
        if (names.size < 2) names.joinToString() else names.dropLast(1).joinToString() + " and " + names.last()
}
