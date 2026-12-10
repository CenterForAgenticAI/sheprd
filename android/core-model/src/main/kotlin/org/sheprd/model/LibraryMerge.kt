package org.sheprd.model

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlinx.serialization.Serializable

/** How a computer last answered for its library. */
sealed interface LibraryAnswer {
    /** Not asked yet, or still answering: only what the phone kept shows. */
    data object Waiting : LibraryAnswer
    data object Current : LibraryAnswer
    data object Unreachable : LibraryAnswer

    /** Its Sheprd predates the Library (HTTP 404). */
    data object Outdated : LibraryAnswer
    data class Failed(val message: String) : LibraryAnswer
}

/** What one paired computer's library gave so far, newest first. */
data class LibraryShelf(
    val device: String,
    val name: String,
    val answer: LibraryAnswer = LibraryAnswer.Waiting,
    val listing: LibraryListing = LibraryListing(),
    /** Whether [listing] is what the phone kept, rather than an answer. */
    val seeded: Boolean = false,
) {
    val hasMore: Boolean get() = answer == LibraryAnswer.Current && listing.more

    /** With a fresh first [page]: older pages already read stay when the new one reaches them. */
    fun refreshed(page: LibraryListing): LibraryShelf {
        val end = page.end
        val newest = listing.items.firstOrNull()?.cursor
        val reaches = !seeded && page.more && end != null && newest != null && end <= newest
        val older = if (reaches) listing.items.filter { it.cursor < end!! } else emptyList()
        val goesOn = older.isNotEmpty()
        return copy(
            answer = LibraryAnswer.Current,
            seeded = false,
            listing = page.copy(
                items = page.items + older,
                more = if (goesOn) listing.more else page.more,
                end = if (goesOn) listing.end else page.end,
            ),
        )
    }

    /** With the next [page] after the last one. */
    fun extended(page: LibraryListing): LibraryShelf = copy(
        answer = LibraryAnswer.Current,
        listing = page.copy(
            items = listing.items + page.items,
            end = page.end ?: listing.end,
            // A page that does not move on would be asked for again without end.
            more = page.more && page.end != null && listing.end.let { it == null || page.end < it },
        ),
    )
}

/** An item of the merged list, and the paired computers that listed it. */
@Serializable
data class LibraryEntry(val item: LibraryItem, val devices: List<String>) {
    val id: String get() = item.id
}

/** How many items match over every computer: exact, or at least that many. */
data class LibraryTotal(val count: Int, val exact: Boolean) {
    val label: String get() = if (exact) "$count" else "$count+"
}

/** A day's items under its name. */
data class LibraryDay(val title: String, val entries: List<LibraryEntry>)

/**
 * Every paired computer's library as one list. Computers read each other's
 * libraries, so the same item comes from several of them.
 */
object LibraryMerge {
    /**
     * The items of [shelves], each once, newest first. A computer that still
     * has older items hides what the others have beyond its last page, so a
     * later page only ever adds at the end.
     */
    fun entries(shelves: List<LibraryShelf>): List<LibraryEntry> {
        val floor = floor(shelves)
        val byId = LinkedHashMap<String, LibraryEntry>()
        for (shelf in shelves) {
            for (item in shelf.listing.items) {
                val known = byId[item.id]
                byId[item.id] = if (known == null) LibraryEntry(item, listOf(shelf.device)) else known.with(item, shelf.device)
            }
        }
        val links = HashMap<String, Int>()
        val merged = ArrayList<LibraryEntry>(byId.size)
        for (entry in byId.values.sortedByDescending { it.item.cursor }) {
            if (floor != null && entry.item.cursor < floor) break
            val url = entry.item.url.takeIf { entry.item.kind == LibraryKind.LINK }
            val sent = url?.let(links::get)
            if (sent != null) {
                // Sent before too: the newest stands for all of them.
                val newest = merged[sent]
                merged[sent] = newest.copy(item = newest.item.copy(shared = maxOf(newest.item.shared, entry.item.shared)))
                continue
            }
            url?.let { links[it] = merged.size }
            merged += entry
        }
        return merged
    }

    /** The computers whose next page the list needs to go on: those that hold it back. */
    fun holdingBack(shelves: List<LibraryShelf>): List<LibraryShelf> {
        val floor = floor(shelves) ?: return emptyList()
        return shelves.filter { it.hasMore && it.listing.end == floor }
    }

    fun hasMore(shelves: List<LibraryShelf>): Boolean = shelves.any { it.hasMore }

    /**
     * How many items of [kind] there are. Computers that read all of each
     * other's items count the same, which is the count; otherwise no total
     * can be told from theirs, and the largest is the least there is.
     */
    fun total(shelves: List<LibraryShelf>, kind: LibraryKind): LibraryTotal? {
        val counts = shelves.filter { it.answer == LibraryAnswer.Current }.map { it.listing.counts }
        val largest = counts.maxOfOrNull { it.of(kind) } ?: return null
        return LibraryTotal(largest, exact = counts.filter { it.of(kind) > 0 }.distinct().size <= 1)
    }

    /** Every computer there are items from, each once, by name. */
    fun hosts(shelves: List<LibraryShelf>): List<LibraryHost> =
        shelves.flatMap { it.listing.hosts }.distinctBy { it.id }.sortedBy { it.label.lowercase() }

    fun repositories(shelves: List<LibraryShelf>): List<String> =
        shelves.flatMap { it.listing.repositories }.distinct().sortedBy { it.lowercase() }

    /** [entries] under the day each was sent. */
    fun days(
        entries: List<LibraryEntry>,
        nowMs: Long,
        zone: ZoneId = ZoneId.systemDefault(),
        locale: Locale = Locale.getDefault(),
    ): List<LibraryDay> {
        val today = Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate()
        return entries
            .groupBy { Instant.ofEpochMilli(it.item.at).atZone(zone).toLocalDate() }
            .map { (day, sent) -> LibraryDay(dayTitle(day, today, locale), sent) }
    }

    /** The day an item was sent [at], as its section is titled. */
    fun day(at: Long, nowMs: Long, zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String {
        fun date(ms: Long) = Instant.ofEpochMilli(ms).atZone(zone).toLocalDate()
        return dayTitle(date(at), date(nowMs), locale)
    }

    /** The day for a row that no day's title is above: null today, when the time says enough. */
    fun shortDay(at: Long, nowMs: Long, zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String? {
        val day = Instant.ofEpochMilli(at).atZone(zone).toLocalDate()
        val today = Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate()
        return when {
            day == today -> null
            day == today.minusDays(1) -> "Yesterday"
            else -> DateTimeFormatter.ofPattern(if (day.year == today.year) "d MMM" else "MMM yyyy", locale).format(day)
        }
    }

    private fun dayTitle(day: LocalDate, today: LocalDate, locale: Locale): String = when {
        day == today -> "Today"
        day == today.minusDays(1) -> "Yesterday"
        else -> DateTimeFormatter.ofPattern(if (day.year == today.year) "EEEE d MMMM" else "d MMMM yyyy", locale).format(day)
    }

    /** The newest place a computer with older items stopped at. */
    private fun floor(shelves: List<LibraryShelf>): LibraryCursor? =
        shelves.filter { it.hasMore }.mapNotNull { it.listing.end }.maxOrNull()

    /** A change, such as a purge or sending it again, reaches the computers that read this one later: the newest copy tells. */
    private fun LibraryEntry.with(other: LibraryItem, device: String): LibraryEntry = copy(
        item = (if (other.version > item.version) other else item).copy(
            hasThumb = item.hasThumb || other.hasThumb,
            shared = maxOf(item.shared, other.shared),
        ),
        devices = if (device in devices) devices else devices + device,
    )
}

/** Which paired computer an item's chat and file are on. */
object LibraryPlaces {
    /** A paired computer: how it names itself, the panes it lists, and its [LibraryHost.id] once its library told it. */
    data class Place(val device: String, val names: List<String>, val panes: Set<String>, val hostId: String? = null)

    /** The paired computer the item was sent on, or null when it is not paired. */
    fun home(item: LibraryItem, places: List<Place>): Place? {
        places.firstOrNull { it.hostId != null && it.hostId == item.host.id }?.let { return it }
        val label = plain(item.host.label).ifEmpty { return null }
        // By name only among computers that have not said which they are: the others are not it.
        return places.firstOrNull { place -> place.hostId == null && place.names.any { plain(it) == label } }
    }

    /** The pane of the item's chat, or null once the chat is closed or its computer is not paired. */
    fun chat(item: LibraryItem, places: List<Place>): PaneKey? {
        val pane = item.pane ?: return null
        // Panes are only unique on one computer, so never look for it on another.
        return home(item, places)?.takeIf { pane in it.panes }?.let { PaneKey(it.device, pane) }
    }

    /** Where to ask for the item's file, the computer it was sent on first. */
    fun sources(entry: LibraryEntry, places: List<Place>): List<String> =
        (listOfNotNull(home(entry.item, places)?.device) + entry.devices + places.map { it.device }).distinct()

    private fun plain(name: String): String = name.trim().lowercase().removeSuffix(".local")
}
