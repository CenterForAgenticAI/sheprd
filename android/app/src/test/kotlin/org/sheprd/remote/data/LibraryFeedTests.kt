package org.sheprd.remote.data

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.LibraryAnswer
import org.sheprd.model.LibraryAuthor
import org.sheprd.model.LibraryCursor
import org.sheprd.model.LibraryHost
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryListing
import org.sheprd.model.LibraryQuery
import org.sheprd.model.LibraryShelf
import org.sheprd.remote.net.RemoteStatusException

@OptIn(ExperimentalCoroutinesApi::class)
class LibraryFeedTests {
    private fun item(id: String, at: Long, title: String = id) =
        LibraryItem(id, LibraryKind.MEDIA, LibraryAuthor.AGENT, at, title = title, kept = true, host = LibraryHost("h", "studio"))

    private fun page(vararg items: LibraryItem, more: Boolean = false) =
        LibraryListing(items.toList(), more, items.lastOrNull()?.cursor)

    private class Fake : LibrarySource {
        var computers = listOf("mac", "pc")
        var offline = emptySet<String>()
        val kept = HashMap<Pair<String, LibraryKind?>, LibraryListing>()
        val asked = ArrayList<Triple<String, LibraryQuery, LibraryCursor?>>()
        var answer: suspend (String, LibraryCursor?) -> LibraryListing = { _, _ -> LibraryListing() }

        override fun computers() = computers.map { LibrarySource.Computer(it, it, it !in offline) }
        override suspend fun page(device: String, query: LibraryQuery, before: LibraryCursor?, limit: Int): LibraryListing {
            asked += Triple(device, query, before)
            return answer(device, before)
        }
        override suspend fun kept(device: String, kind: LibraryKind?) = kept[device to kind]
        override suspend fun keep(device: String, kind: LibraryKind?, listing: LibraryListing) {
            kept[device to kind] = listing
        }
    }

    private val source = Fake()
    private var now = 0L

    private fun TestScope.feed(query: LibraryQuery = LibraryQuery()) =
        LibraryFeed(query, source, CoroutineScope(StandardTestDispatcher(testScheduler)), now = { now })

    private val LibraryFeed.ids get() = state.value.entries.map { it.id }

    @Test
    fun `what the phone kept shows until each computer answers`() = runTest {
        source.kept["mac" to null] = page(item("old", 1), more = true)
        val mac = CompletableDeferred<LibraryListing>()
        source.answer = { device, _ -> if (device == "mac") mac.await() else page(item("b", 5)) }
        val feed = feed()

        feed.refresh()
        assertEquals("asking shows before any answer", setOf("mac", "pc"), feed.state.value.asking)
        assertTrue(feed.state.value.opening)
        runCurrent()
        assertEquals(listOf("b", "old"), feed.ids)
        assertEquals(setOf("mac"), feed.state.value.asking)

        mac.complete(page(item("a", 9)))
        runCurrent()
        assertEquals("the answer takes the kept page's place", listOf("a", "b"), feed.ids)
        assertTrue(feed.state.value.asking.isEmpty())
        assertEquals(listOf("a"), source.kept["mac" to null]?.items?.map { it.id })
    }

    @Test
    fun `an unreachable computer is named and still shows what was kept`() = runTest {
        source.offline = setOf("pc")
        source.kept["pc" to null] = page(item("old", 1), item("draft", 0))
        source.answer = { _, _ -> page(item("a", 9)) }
        val feed = feed(LibraryQuery(words = "OLD"))
        feed.refresh()
        runCurrent()
        assertEquals("kept items are searched on the phone", listOf("a", "old"), feed.ids)
        assertEquals(listOf("pc"), feed.state.value.unreachable)
        assertEquals(listOf("mac"), source.asked.map { it.first })
        assertFalse("a search is not the first page", "mac" to null in source.kept)

        source.offline = emptySet()
        feed.refresh()
        runCurrent()
        assertEquals(emptyList<String>(), feed.state.value.unreachable)
        assertEquals("only the computer that came back is asked", listOf("mac", "pc"), source.asked.map { it.first })
    }

    @Test
    fun `a kind without its own kept page opens from everything kept`() = runTest {
        source.offline = setOf("mac", "pc")
        source.kept["mac" to null] = page(item("a", 2), item("b", 1).copy(kind = LibraryKind.FILE))
        val feed = feed(LibraryQuery(kind = LibraryKind.FILE))
        feed.refresh()
        runCurrent()
        assertEquals(listOf("b"), feed.ids)
    }

    @Test
    fun `failures tell an old Sheprd, a refusal, and silence apart`() = runTest {
        source.computers = listOf("old", "cross", "gone")
        source.kept["old" to null] = page(item("a", 1))
        source.answer = { device, _ ->
            throw when (device) {
                "old" -> RemoteStatusException(404, "Not found")
                "cross" -> RemoteStatusException(500, "broken")
                else -> IOException("timeout")
            }
        }
        val feed = feed()
        feed.refresh()
        runCurrent()
        assertEquals(
            listOf(LibraryAnswer.Outdated, LibraryAnswer.Failed("broken"), LibraryAnswer.Unreachable),
            feed.state.value.shelves.map { it.answer },
        )
        assertEquals(emptyList<String>(), feed.ids)
        assertEquals("cross: broken", feed.state.value.failure)
        assertFalse(feed.state.value.allOutdated)
        assertTrue(feed.state.value.asking.isEmpty())
    }

    @Test
    fun `more reads only the computer that holds the list back`() = runTest {
        source.answer = { device, before ->
            when {
                device == "pc" -> page(item("c", 4))
                before == null -> page(item("a", 9), item("b", 8), more = true)
                else -> page(item("d", 3))
            }
        }
        val feed = feed()
        feed.refresh()
        runCurrent()
        assertEquals(listOf("a", "b"), feed.ids)
        source.asked.clear()

        feed.loadMore()
        feed.loadMore()
        assertTrue(feed.state.value.loadingMore)
        runCurrent()
        assertEquals(listOf(Triple("mac", LibraryQuery(), LibraryCursor(8, "b"))), source.asked)
        assertEquals(listOf("a", "b", "c", "d"), feed.ids)
        assertFalse(feed.state.value.loadingMore || feed.state.value.hasMore)
    }

    @Test
    fun `nothing is called empty while older pages may hold something`() {
        val hidden = LibraryListing(emptyList(), more = true, end = LibraryCursor(9, "b"))
        val shelf = LibraryShelf("mac", "mac", LibraryAnswer.Current, hidden)
        assertTrue(LibraryFeedState(LibraryQuery(), listOf(shelf)).opening)
        assertTrue(LibraryFeedState(LibraryQuery(), listOf(shelf)).hasMore)
        val read = shelf.copy(listing = hidden.copy(more = false))
        assertTrue(!LibraryFeedState(LibraryQuery(), listOf(read)).opening)
    }

    @Test
    fun `a failed next page ends the wait and lets the others go on`() = runTest {
        source.answer = { device, before ->
            when {
                device == "pc" -> page(item("c", 4))
                before == null -> page(item("a", 9), more = true)
                else -> throw IOException("gone")
            }
        }
        val feed = feed()
        feed.refresh()
        runCurrent()
        feed.loadMore()
        runCurrent()
        assertEquals(listOf("a", "c"), feed.ids)
        assertEquals(listOf("mac"), feed.state.value.unreachable)
        assertFalse(feed.state.value.loadingMore)
    }

    @Test
    fun `a fresh answer is not asked for again unless pulled`() = runTest {
        source.answer = { _, _ -> page(item("a", 9)) }
        val feed = feed()
        feed.refresh()
        runCurrent()
        feed.refresh()
        runCurrent()
        assertEquals(2, source.asked.size)
        feed.refresh(force = true)
        runCurrent()
        assertEquals(4, source.asked.size)
        now = 60_000
        feed.refresh()
        runCurrent()
        assertEquals(6, source.asked.size)
    }

    @Test
    fun `a forgotten computer leaves the list`() = runTest {
        source.answer = { device, _ -> page(item(device, 9)) }
        val feed = feed()
        feed.refresh()
        runCurrent()
        source.computers = listOf("pc")
        feed.refresh()
        assertEquals(listOf("pc"), feed.ids)
    }
}
