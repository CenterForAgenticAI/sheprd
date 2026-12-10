package org.sheprd.model

/** What rows, cards, and viewers say of a Library item. */
object LibraryText {
    /** Under the title: a link's address, or what else is known of the file. */
    fun summary(item: LibraryItem): String? {
        if (item.kind == LibraryKind.LINK) return item.url?.let(::shortWebAddress)
        val about = item.detail ?: item.name?.takeIf { it != item.label && item.kind == LibraryKind.FILE }
            ?: "Live page".takeIf { item.kind == LibraryKind.MOCKUP }
        // A picture's size says little beside the picture.
        val size = item.size?.takeIf { item.kind != LibraryKind.MEDIA }?.let(::formatByteSize)
        return listOfNotNull("File purged".takeIf { item.purged }, about, size).joinToString(" · ").ifEmpty { null }
    }

    /** How often a link was sent, or null for once. */
    fun shared(item: LibraryItem): String? = if (item.shared > 1) "Sent ${item.shared} times" else null

    /** The chat and computer it came from. */
    fun source(item: LibraryItem): String = listOf(item.chat, item.host.label).filter { it.isNotBlank() }.joinToString(" · ")

    /** Everything a row or card shows, as TalkBack reads it. */
    fun spoken(item: LibraryItem, time: String): String {
        val kind = when (item.kind) {
            LibraryKind.MEDIA -> if (item.isVideo) "Video" else "Picture"
            LibraryKind.MOCKUP -> "Live page"
            LibraryKind.FILE -> "File"
            LibraryKind.LINK -> "Link"
        }
        val sender = if (item.author == LibraryAuthor.USER) "sent by you" else "from ${AgentMark.displayName(item.agent)}"
        return listOfNotNull(kind, item.label.takeIf { it != kind }, summary(item).takeIf { it != kind }, shared(item)?.lowercase(), sender, source(item).ifEmpty { null }, time)
            .joinToString(", ")
    }

    /** Why an item's chat cannot be shown. */
    fun closedChat(item: LibraryItem, paired: Boolean): String =
        if (paired || item.host.label.isBlank()) "This chat is closed." else "This chat is on ${item.host.label}, which isn't paired with this phone."

    /** Says which computers are missing from the list, or null when all answered. */
    fun unreachable(names: List<String>): String? = when {
        names.isEmpty() -> null
        names.size == 1 -> "${names[0]} can't be reached. Showing what this phone kept from it."
        else -> "${names.dropLast(1).joinToString()} and ${names.last()} can't be reached. Showing what this phone kept from them."
    }
}
