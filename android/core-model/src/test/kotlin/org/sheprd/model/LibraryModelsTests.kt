package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryModelsTests {
    private val a = "0B7C0F6E-1111-4222-8333-000000000001"
    private val b = "0b7c0f6e-1111-4222-8333-000000000002"

    @Test
    fun `a listing decodes with its optional fields absent`() {
        val listing = LibraryListing.decode(
            """{"items":[
                {"id":"$a","kind":"media","author":"user","at":2000,"title":"Variant A","detail":"Glass","name":"a.png",
                 "mime":"image/png","size":12,"path":"/tmp/a.png","sha":"ff","kept":true,"has_thumb":true,
                 "host":{"id":"h1","label":"studio"},"agent":"claude","chat":"Ideas","entry":4,"pane":"p1",
                 "repository":"sheprd","session":"s","shared":1},
                {"id":"$b","kind":"link","author":"agent","at":1000,"url":"https://example.com/a","kept":false,"has_thumb":false,
                 "host":{"id":"h1","label":"studio"},"agent":"","chat":"","entry":0,"session":""}
               ],"more":true,"counts":{"media":3,"mockup":0,"file":1,"link":9},
               "hosts":[{"id":"h1","label":"studio"}],"repositories":["sheprd"],"stored":{"files":1,"bytes":12},
               "here":{"id":"h1","label":"studio"}}""",
        )

        val (picture, link) = listing.items
        assertEquals(a.lowercase(), picture.id)
        assertEquals(LibraryAuthor.USER, picture.author)
        assertEquals("p1", picture.pane)
        assertFalse(picture.purged)
        assertEquals("example.com", link.label)
        assertEquals(1, link.shared)
        assertFalse("a link has no file to purge", link.purged)
        assertTrue(listing.more)
        assertEquals(LibraryCursor(1000, b), listing.end)
        assertEquals(9, listing.counts.of(LibraryKind.LINK))
        assertEquals(listOf(LibraryHost("h1", "studio")), listing.hosts)
        assertEquals(LibraryHost("h1", "studio"), listing.here)
        val kept = SheprdJson.encodeToString(LibraryListing.serializer(), listing)
        assertEquals("the phone keeps it all", listing, SheprdJson.decodeFromString(LibraryListing.serializer(), kept))
        assertNull(LibraryListing.decode("""{"items":[]}""").here)
    }

    @Test
    fun `an unknown kind is skipped, and the next page still starts after it`() {
        val listing = LibraryListing.decode(
            """{"items":[{"id":"$a","kind":"file","author":"robot","at":5,"host":{"id":"h","label":"m"}},
                {"id":"$b","kind":"hologram","author":"agent","at":4}],"more":true}""",
        )
        assertEquals(listOf(a.lowercase()), listing.items.map { it.id })
        assertEquals(LibraryAuthor.AGENT, listing.items.single().author)
        assertEquals(LibraryCursor(4, b), listing.end)
    }

    @Test
    fun `ids that are not ids and links that are not web addresses are refused`() {
        val listing = LibraryListing.decode(
            """{"items":[{"id":"../../etc/passwd","kind":"file","author":"agent","at":5},
                {"id":"$a","kind":"link","author":"agent","at":4,"url":"intent://evil"},
                {"id":"$b","kind":"link","author":"agent","at":3},
                "text"],"more":true}""",
        )
        assertEquals(emptyList<LibraryItem>(), listing.items)
        assertEquals(LibraryCursor(3, b), listing.end)
    }

    @Test
    fun `an answer without items has no next page`() {
        assertFalse(LibraryListing.decode("""{"items":[],"more":true}""").more)
        assertEquals(LibraryListing(), LibraryListing.decode("[]"))
    }

    @Test
    fun `a query encodes what it filters by and where its page starts`() {
        val query = LibraryQuery(LibraryKind.LINK, LibraryAuthor.AGENT, "h 1", "a&b", " café ")
        assertEquals(
            "kind=link&author=agent&host=h%201&repository=a%26b&q=caf%C3%A9&before=7&before_id=$b&limit=60",
            query.parameters(LibraryCursor(7, b), 60),
        )
        assertEquals("limit=5", LibraryQuery().parameters(null, 5))
    }

    @Test
    fun `words match an item in any order, its chat's title too`() {
        val item = DemoLibrary.items(0).first { it.kind == LibraryKind.LINK }
        assertTrue(LibraryQuery(words = "SHIP pull/412").matches(item))
        assertFalse(LibraryQuery(words = "ship nothing").matches(item))
        assertFalse(LibraryQuery(kind = LibraryKind.MEDIA).matches(item))
        assertFalse(LibraryQuery(author = LibraryAuthor.USER).matches(item))
    }

    @Test
    fun `addresses and file types read short`() {
        assertEquals("github.com/a/b", shortWebAddress("https://www.github.com/a/b/"))
        assertEquals("github.com", webHost("https://www.github.com/a/b/"))
        val file = DemoLibrary.items(0).first { it.kind == LibraryKind.FILE }
        assertEquals("CSV", file.extension)
        assertNull(file.copy(name = "Makefile").extension)
        assertNull(file.copy(name = "a.verylong").extension)
    }

    @Test
    fun `the demo lists its items newest first, counted whatever the kind`() {
        val now = 1_000_000_000_000
        val listing = DemoLibrary.listing("demo-studio", LibraryQuery(kind = LibraryKind.MEDIA), now)
        assertTrue(listing.items.isNotEmpty() && listing.items.all { it.kind == LibraryKind.MEDIA })
        assertEquals(listing.items.size, listing.counts.media)
        assertTrue(listing.counts.link > 0)
        assertEquals(LibraryHost("demo-studio", "Studio"), listing.here)
        val all = DemoLibrary.items(now)
        assertEquals(all.sortedByDescending { it.at }, all)
        assertEquals(all.size, all.map { it.id }.distinct().size)
        assertEquals(1L, DemoLibrary.purgeable("demo-studio", LibraryPurgeAge.QUARTER.before(now), now).files)
    }

    @Test
    fun `rows say what an item is and where it came from`() {
        val items = DemoLibrary.items(0)
        val link = items.first { it.kind == LibraryKind.LINK }
        assertEquals("example.com/forecast/pull/412", LibraryText.summary(link))
        assertEquals("Sent 3 times", LibraryText.shared(link))
        assertNull(LibraryText.shared(items.last()))
        assertEquals("Ship the widget fix · Studio", LibraryText.source(link))
        assertEquals("148 tests, all passing · 80 B", LibraryText.summary(items.first { it.kind == LibraryKind.FILE }))
        assertEquals("File purged", LibraryText.summary(items.first { it.purged }))
        val page = items.first { it.kind == LibraryKind.MOCKUP }
        assertTrue(LibraryText.summary(page)!!.startsWith("Live page · "))
        val sketch = items.first { it.kind == LibraryKind.MEDIA }
        assertEquals(
            "Picture, Widget on the Home screen, After a background fetch, light and dark, from Claude, Weather widget · Studio, 22:04",
            LibraryText.spoken(sketch, "22:04"),
        )
    }

    @Test
    fun `missing computers and chats are named`() {
        assertNull(LibraryText.unreachable(emptyList()))
        assertEquals("a, b and c can't be reached. Showing what this phone kept from them.", LibraryText.unreachable(listOf("a", "b", "c")))
        val item = DemoLibrary.items(0).first()
        assertEquals("This chat is closed.", LibraryText.closedChat(item, paired = true))
        assertEquals("This chat is on Studio, which isn't paired with this phone.", LibraryText.closedChat(item, paired = false))
    }

    @Test
    fun `the demo's open chats are ones its computers list`() {
        for (device in DemoData.computers.map { it.device }) {
            val panes = DemoData.home(device)!!.workspaces.flatMap { it.chats }.map { it.pane }
            val named = DemoLibrary.items().filter { it.host.id == device }.mapNotNull { it.pane }.filter { it != "closed" }
            assertTrue(named.isNotEmpty() && panes.containsAll(named))
        }
    }

    @Test
    fun `a file is saved under its name, or one its type can be told from`() {
        fun item(name: String?, mime: String?, kind: LibraryKind = LibraryKind.MEDIA) =
            LibraryItem("a", kind, LibraryAuthor.AGENT, 1, name = name, mime = mime, host = LibraryHost("h", "mac")).fileName
        assertEquals("picture.png", item(null, "image/png"))
        assertEquals("picture.jpg", item("", "image/jpeg"))
        assertEquals("page.html", item(null, "text/html", LibraryKind.MOCKUP))
        assertEquals("_etc_a b.pdf", item("/etc/a b.pdf", "application/pdf", LibraryKind.FILE))
    }
}
