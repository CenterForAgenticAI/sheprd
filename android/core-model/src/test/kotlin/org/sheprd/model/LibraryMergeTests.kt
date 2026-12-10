package org.sheprd.model

import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryMergeTests {
    private val studio = LibraryHost("h1", "studio")

    private fun item(id: String, at: Long, kind: LibraryKind = LibraryKind.MEDIA, url: String? = null, shared: Int = 1, kept: Boolean = true) =
        LibraryItem(id, kind, LibraryAuthor.AGENT, at, url = url, kept = kept, host = studio, shared = shared)

    private fun shelf(
        device: String, vararg items: LibraryItem, more: Boolean = false,
        answer: LibraryAnswer = LibraryAnswer.Current, counts: LibraryCounts = LibraryCounts(),
    ) = LibraryShelf(device, device, answer, LibraryListing(items.toList(), more, items.lastOrNull()?.cursor, counts))

    private fun ids(vararg shelves: LibraryShelf) = LibraryMerge.entries(shelves.toList()).map { it.id }

    @Test
    fun `the same item from two computers shows once and knows both`() {
        val purged = item("a", 3, kept = false)
        val entries = LibraryMerge.entries(
            listOf(shelf("mac", item("a", 3), item("b", 1)), shelf("pc", purged.copy(hasThumb = true), item("c", 2))),
        )
        assertEquals(listOf("a", "c", "b"), entries.map { it.id })
        assertEquals(listOf("mac", "pc"), entries.first().devices)
        assertTrue(entries.first().item.hasThumb)
    }

    @Test
    fun `the newest copy of an item tells whether it was purged`() {
        fun copy(version: Long, kept: Boolean, at: Long = 3) = item("a", at, kept = kept).copy(version = version, title = "v$version")
        fun merged(one: LibraryItem, two: LibraryItem) = LibraryMerge.entries(listOf(shelf("mac", one), shelf("pc", two))).single().item
        assertTrue(merged(copy(1, kept = true), copy(2, kept = false)).purged)
        assertTrue(merged(copy(2, kept = false), copy(1, kept = true)).purged)
        // Sent again after the purge, which one computer has not read yet.
        val again = merged(copy(2, kept = false), copy(3, kept = true, at = 9))
        assertEquals(listOf(false, "v3", 9L), listOf(again.purged, again.title, again.at))
    }

    @Test
    fun `items sent at the same time keep one order`() {
        assertEquals(listOf("c", "b", "a"), ids(shelf("mac", item("b", 5)), shelf("pc", item("c", 5), item("a", 5))))
    }

    @Test
    fun `a link sent again is one row, the newest`() {
        val entries = LibraryMerge.entries(
            listOf(
                shelf("mac", item("a", 9, LibraryKind.LINK, "https://x.org")),
                shelf("pc", item("b", 5, LibraryKind.LINK, "https://x.org", shared = 4), item("c", 4, LibraryKind.LINK, "https://y.org")),
            ),
        )
        assertEquals(listOf("a", "c"), entries.map { it.id })
        assertEquals(4, entries.first().item.shared)
    }

    @Test
    fun `a page that arrives later only adds at the end`() {
        val pc = shelf("pc", item("b", 8), item("d", 4), item("e", 2))
        val mac = shelf("mac", item("a", 9), item("c", 7), more = true)
        val before = ids(mac, pc)
        assertEquals("d and e wait for what mac has before them", listOf("a", "b", "c"), before)
        assertEquals(listOf("mac"), LibraryMerge.holdingBack(listOf(mac, pc)).map { it.device })

        val after = mac.extended(LibraryListing(listOf(item("f", 5), item("g", 3)), more = false, end = LibraryCursor(3, "g")))
        val all = ids(after, pc)
        assertEquals(before, all.take(before.size))
        assertEquals(listOf("a", "b", "c", "f", "d", "g", "e"), all)
        assertFalse(LibraryMerge.hasMore(listOf(after, pc)))
    }

    @Test
    fun `the computer that stopped at the newest place is asked next`() {
        val mac = shelf("mac", item("a", 9), more = true)
        val pc = shelf("pc", item("b", 8), item("c", 2), more = true)
        assertEquals(listOf("a"), ids(mac, pc))
        assertEquals(listOf("mac"), LibraryMerge.holdingBack(listOf(mac, pc)).map { it.device })
    }

    @Test
    fun `a computer that cannot be reached holds nothing back`() {
        val gone = shelf("mac", item("a", 9), more = true, answer = LibraryAnswer.Unreachable)
        assertEquals(listOf("a", "b"), ids(gone, shelf("pc", item("b", 1))))
        assertFalse(LibraryMerge.hasMore(listOf(gone)))
    }

    @Test
    fun `a page that does not move on ends the list`() {
        val mac = shelf("mac", item("a", 9), more = true)
        assertFalse(mac.extended(LibraryListing(emptyList(), more = true)).hasMore)
        assertFalse(mac.extended(LibraryListing(listOf(item("a", 9)), more = true, end = LibraryCursor(9, "a"))).hasMore)
    }

    @Test
    fun `a refresh keeps the older pages it reaches`() {
        val read = shelf("mac", item("c", 9), item("b", 8), item("a", 1), more = true)
        val fresh = LibraryListing(listOf(item("d", 10), item("c", 9)), more = true, end = LibraryCursor(9, "c"))
        val kept = read.refreshed(fresh)
        assertEquals(listOf("d", "c", "b", "a"), kept.listing.items.map { it.id })
        assertEquals(LibraryCursor(1, "a"), kept.listing.end)

        val far = LibraryListing(listOf(item("z", 30), item("y", 20)), more = true, end = LibraryCursor(20, "y"))
        assertEquals("a gap starts over", listOf("z", "y"), read.refreshed(far).listing.items.map { it.id })

        val whole = LibraryListing(listOf(item("d", 10)), more = false, end = LibraryCursor(10, "d"))
        assertEquals("the whole library is all there is", listOf("d"), read.refreshed(whole).listing.items.map { it.id })
    }

    @Test
    fun `counts are exact only when the computers agree`() {
        val counts = LibraryCounts(media = 12, link = 3)
        val mac = shelf("mac", counts = counts)
        assertEquals("12", LibraryMerge.total(listOf(mac, shelf("pc", counts = counts)), LibraryKind.MEDIA)?.label)
        assertEquals("12", LibraryMerge.total(listOf(mac, shelf("new")), LibraryKind.MEDIA)?.label)
        assertEquals("12+", LibraryMerge.total(listOf(mac, shelf("pc", counts = LibraryCounts(media = 5))), LibraryKind.MEDIA)?.label)
        assertNull(LibraryMerge.total(listOf(shelf("pc", answer = LibraryAnswer.Outdated)), LibraryKind.MEDIA))
    }

    @Test
    fun `items are grouped under the day they were sent`() {
        val day = 86_400_000L
        val now = java.time.Instant.parse("2026-12-09T15:00:00Z").toEpochMilli()
        val entries = listOf(now, now - day, now - 2 * day, now - 400 * day).mapIndexed { index, at -> LibraryEntry(item("$index", at), listOf("mac")) }
        assertEquals(
            listOf("Today", "Yesterday", "Monday 7 December", "4 November 2025"),
            LibraryMerge.days(entries, now, ZoneOffset.UTC, Locale.UK).map { it.title },
        )
        assertEquals(
            listOf(null, "Yesterday", "7 Dec", "Nov 2025"),
            entries.map { LibraryMerge.shortDay(it.item.at, now, ZoneOffset.UTC, Locale.UK) },
        )
    }

    @Test
    fun `a chat is only looked for on the computer it was on`() {
        val sent = item("a", 1).copy(pane = "p1", host = LibraryHost("h1", "Studio.local"))
        val studio = LibraryPlaces.Place("d1", listOf("My Mac", "studio"), setOf("p1"))
        val other = LibraryPlaces.Place("d2", listOf("laptop"), setOf("p1"))
        assertEquals(PaneKey("d1", "p1"), LibraryPlaces.chat(sent, listOf(other, studio)))
        assertNull("another computer's p1 is another chat", LibraryPlaces.chat(sent, listOf(other)))
        assertNull("closed", LibraryPlaces.chat(sent, listOf(studio.copy(panes = emptySet()))))
        assertEquals(
            listOf("d1", "d2", "d3"),
            LibraryPlaces.sources(LibraryEntry(sent, listOf("d2")), listOf(LibraryPlaces.Place("d3", listOf("x"), emptySet()), other, studio)),
        )
    }

    @Test
    fun `a renamed computer is still found by its id`() {
        val sent = item("a", 1).copy(pane = "p1", host = LibraryHost("h1", "old-name"))
        val renamed = LibraryPlaces.Place("d1", listOf("new-name"), setOf("p1"), hostId = "h1")
        val namesake = LibraryPlaces.Place("d2", listOf("old-name"), setOf("p1"))
        assertEquals(PaneKey("d1", "p1"), LibraryPlaces.chat(sent, listOf(namesake, renamed)))
        assertEquals(listOf("d1", "d2"), LibraryPlaces.sources(LibraryEntry(sent, listOf("d2")), listOf(namesake, renamed)))
    }

    @Test
    fun `two computers with the same label are told apart by id`() {
        val first = LibraryPlaces.Place("d1", listOf("mac"), setOf("p1"), hostId = "h1")
        val second = LibraryPlaces.Place("d2", listOf("mac"), setOf("p1"), hostId = "h2")
        fun sent(host: String) = item("a", 1).copy(pane = "p1", host = LibraryHost(host, "mac"))
        assertEquals(PaneKey("d1", "p1"), LibraryPlaces.chat(sent("h1"), listOf(first, second)))
        assertEquals(PaneKey("d2", "p1"), LibraryPlaces.chat(sent("h2"), listOf(first, second)))
        assertEquals("d2", LibraryPlaces.sources(LibraryEntry(sent("h2"), listOf("d1")), listOf(first, second)).first())
        assertNull("a third one that is not paired", LibraryPlaces.chat(sent("h3"), listOf(first, second)))
        assertEquals("one that has not said", "d3", LibraryPlaces.home(sent("h3"), listOf(first, second, first.copy(device = "d3", hostId = null)))?.device)
    }
}
