package org.sheprd.remote.data

import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.SheprdJson
import java.io.IOException
import java.util.Base64

class AnnouncementsTests {
    private class MemoryStore : AnnouncementStore {
        override var kept: Long? = null
        override var closed: AnnouncementClosed? = null
    }

    private val files = AnnouncementFiles(byteArrayOf(0x7b, 0x7d, -1), null, ByteArray(64) { it.toByte() })

    private fun answer(
        serial: Long,
        id: String? = "m1",
        level: String = "warning",
        published: Long = 1L,
        expires: Long? = null,
    ) = buildString {
        append("""{"ok":{"serial":$serial,"expires":2000000000,"message":""")
        if (id == null) {
            append("null")
        } else {
            val until = expires?.let { ""","expires":$it""" }.orEmpty()
            append("""{"id":"$id","level":"$level","title":"Update soon","body":"","link":{"label":"Read","url":"https://sheprd.org/n"},"published":$published$until}""")
        }
        append("}}")
    }

    @Test
    fun keptSerialOnlyGrows() {
        assertEquals(5L, AnnouncementRules.nextKept(null, 5L))
        assertEquals(7L, AnnouncementRules.nextKept(5L, 7L))
        assertEquals(7L, AnnouncementRules.nextKept(7L, 3L))
        assertEquals(7L, AnnouncementRules.nextKept(7L, 7L))
    }

    private fun message(id: String, published: Long) = Announcement(id = id, title = "T", published = published)

    @Test
    fun closingKeepsTheNewestPlaceSoOlderMessagesStayHidden() {
        var closed = AnnouncementRules.close(null, message("b", 20L))
        closed = AnnouncementRules.close(closed, message("a", 10L))
        assertEquals(AnnouncementClosed(20L, "b"), closed)
        assertTrue(AnnouncementRules.hides(closed, message("b", 20L)))
        assertTrue(AnnouncementRules.hides(closed, message("a", 10L)))
        // Same time: the id breaks the tie, as Rust orders them.
        assertTrue(AnnouncementRules.hides(closed, message("a", 20L)))
        assertFalse(AnnouncementRules.hides(closed, message("c", 20L)))
        assertFalse(AnnouncementRules.hides(null, message("a", 10L)))
    }

    @Test
    fun requestCarriesBase64UrlBytesAndNulls() {
        val json = AnnouncementRules.request(files, 1_700_000_000L, null, "20261209.1", AnnouncementClosed(5L, "a"))
        val root = SheprdJson.parseToJsonElement(json).jsonObject
        val url = Base64.getUrlDecoder()
        assertEquals("current_announcement", root.getValue("call").jsonPrimitive.content)
        assertEquals("e33_", root.getValue("file").jsonPrimitive.content)
        assertTrue(url.decode(root.getValue("file").jsonPrimitive.content).contentEquals(files.file))
        assertEquals(JsonNull, root.getValue("openpgp"))
        val ed25519 = root.getValue("ed25519").jsonPrimitive.content
        assertFalse(ed25519.contains('=') || ed25519.contains('+') || ed25519.contains('/'))
        assertTrue(url.decode(ed25519).contentEquals(files.ed25519))
        assertEquals(1_700_000_000L, root.getValue("now").jsonPrimitive.long)
        assertEquals(JsonNull, root.getValue("kept"))
        assertEquals("android", root.getValue("platform").jsonPrimitive.content)
        assertEquals("20261209.1", root.getValue("version").jsonPrimitive.content)
        val closed = root.getValue("closed").jsonObject
        assertEquals(5L, closed.getValue("published").jsonPrimitive.long)
        assertEquals("a", closed.getValue("id").jsonPrimitive.content)
        val kept = AnnouncementRules.request(files, 1L, 42L, "1", null)
        val keptRoot = SheprdJson.parseToJsonElement(kept).jsonObject
        assertEquals(42L, keptRoot.getValue("kept").jsonPrimitive.long)
        assertEquals(JsonNull, keptRoot.getValue("closed"))
    }

    @Test
    fun answerReadsMessageAndRefusesErrors() {
        val read = AnnouncementRules.answer(answer(9L))
        assertEquals(9L, read.serial)
        assertEquals(AnnouncementLevel.WARNING, read.message?.level)
        assertEquals("Read", read.message?.link?.label)
        assertEquals(Long.MAX_VALUE, read.message?.expires)
        assertEquals(77L, AnnouncementRules.answer(answer(9L, expires = 77L)).message?.expires)
        assertNull(AnnouncementRules.answer(answer(9L, id = null)).message)
        assertThrows(AnnouncementRefused::class.java) {
            AnnouncementRules.answer("""{"error":{"kind":"announcements","message":"unsigned"}}""")
        }
        assertThrows(AnnouncementRefused::class.java) { AnnouncementRules.answer("not json") }
    }

    @Test
    fun clientVersionDropsBuildSuffix() {
        assertEquals("20261209.1", AnnouncementRules.clientVersion("20261209.1-debug"))
        assertEquals("1.0.0", AnnouncementRules.clientVersion("1.0.0"))
    }

    @Test
    fun refreshKeepsTheGreaterSerialAndPassesClosed() = runTest {
        val store = MemoryStore().apply { kept = 10L; closed = AnnouncementClosed(0L, "old") }
        val requests = mutableListOf<String>()
        var serial = 12L
        var now = 5_000_000L
        val controller = AnnouncementsController(
            scope = this,
            store = store,
            source = { files },
            call = { requests += it; answer(serial) },
            version = "1",
            nowMillis = { now },
        )
        controller.refresh()?.join()
        assertEquals(12L, store.kept)
        assertEquals("m1", controller.message.value?.id)
        val sent = SheprdJson.parseToJsonElement(requests.single()).jsonObject
        assertEquals(10L, sent.getValue("kept").jsonPrimitive.long)
        assertEquals("old", sent.getValue("closed").jsonObject.getValue("id").jsonPrimitive.content)

        // An answer with a smaller serial leaves the kept one alone.
        serial = 4L
        now += AnnouncementRules.REFRESH_INTERVAL_MILLIS
        controller.refresh()?.join()
        assertEquals(12L, store.kept)
        assertEquals(12L, SheprdJson.parseToJsonElement(requests.last()).jsonObject.getValue("kept").jsonPrimitive.long)
    }

    @Test
    fun refreshRunsAtMostOnceAnHour() = runTest {
        var now = 1_000_000L
        var downloads = 0
        val controller = AnnouncementsController(
            scope = this,
            store = MemoryStore(),
            source = { downloads++; files },
            call = { answer(1L) },
            version = "1",
            nowMillis = { now },
        )
        controller.refresh()?.join()
        now += AnnouncementRules.REFRESH_INTERVAL_MILLIS - 1
        assertNull(controller.refresh())
        now += 1
        controller.refresh()?.join()
        assertEquals(2, downloads)
    }

    @Test
    fun closeHidesAndUndoRestores() = runTest {
        val store = MemoryStore()
        val controller = AnnouncementsController(this, store, { files }, { answer(1L) }, "1", { 1L })
        controller.refresh()?.join()
        val shown = controller.message.value
        controller.close()
        assertNull(controller.message.value)
        assertSame(shown, controller.closed.value)
        assertEquals(AnnouncementClosed(1L, "m1"), store.closed)

        controller.undo()
        assertSame(shown, controller.message.value)
        assertNull(controller.closed.value)
        assertNull(store.closed)

        controller.close()
        controller.forgetUndo()
        controller.undo()
        assertNull(controller.message.value)
    }

    @Test
    fun failuresShowNothing() = runTest {
        val refused = AnnouncementsController(this, MemoryStore(), { files }, { """{"error":{"kind":"announcements"}}""" }, "1", { 1L })
        refused.refresh()?.join()
        assertNull(refused.message.value)

        val offline = AnnouncementsController(this, MemoryStore(), { throw IOException("offline") }, { answer(1L) }, "1", { 1L })
        offline.refresh()?.join()
        assertNull(offline.message.value)

        val unpublished = AnnouncementsController(this, MemoryStore(), { null }, { error("not called") }, "1", { 1L })
        unpublished.refresh()?.join()
        assertNull(unpublished.message.value)
    }

    @Test
    fun demoShowsTheSampleWithoutDownloading() = runTest {
        var downloads = 0
        val store = MemoryStore()
        val controller = AnnouncementsController(this, store, { downloads++; files }, { answer(1L) }, "1", { 1L })
        controller.setDemo(true)
        assertNull(controller.refresh())
        assertEquals(AnnouncementRules.demo, controller.message.value)
        controller.close()
        assertNull(controller.message.value)
        controller.undo()
        assertEquals(AnnouncementRules.demo, controller.message.value)
        assertEquals(0, downloads)
        assertNull(store.closed)
        controller.setDemo(false)
        assertNull(controller.message.value)
    }

    @Test
    fun undoNeverReplacesANewerMessage() = runTest {
        val store = MemoryStore()
        var now = 1_000_000L
        var reply = answer(1L, id = "a", published = 10L)
        val controller = AnnouncementsController(this, store, { files }, { reply }, "1", { now })
        controller.refresh()?.join()
        controller.close()
        // A newer message arrives during the Undo offer.
        reply = answer(2L, id = "b", published = 20L)
        now += AnnouncementRules.REFRESH_INTERVAL_MILLIS
        controller.refresh()?.join()
        assertEquals("b", controller.message.value?.id)
        controller.undo()
        assertEquals("b", controller.message.value?.id)
        assertNull(store.closed)
    }

    @Test
    fun anOlderMessageStaysHiddenOnceTheClosedOneIsGone() = runTest {
        var now = 1_000_000L
        var reply = answer(1L, id = "new", published = 20L)
        val controller = AnnouncementsController(this, MemoryStore(), { files }, { reply }, "1", { now })
        controller.refresh()?.join()
        controller.close()
        controller.forgetUndo()
        reply = answer(2L, id = "old", published = 10L)
        now += AnnouncementRules.REFRESH_INTERVAL_MILLIS
        controller.refresh()?.join()
        assertNull(controller.message.value)
    }

    @Test
    fun anExpiredMessageIsTakenDownWithoutAnotherDownload() = runTest {
        var downloads = 0
        val controller = AnnouncementsController(
            this, MemoryStore(), { downloads++; files }, { answer(1L, expires = 1_100L) }, "1", { 1_000_000L },
        )
        controller.refresh()?.join()
        assertEquals("m1", controller.message.value?.id)
        testScheduler.advanceTimeBy(100_000L - 1L)
        testScheduler.runCurrent()
        assertEquals("m1", controller.message.value?.id)
        testScheduler.advanceTimeBy(2L)
        testScheduler.runCurrent()
        assertNull(controller.message.value)
        assertEquals(1, downloads)

        val stale = AnnouncementsController(this, MemoryStore(), { files }, { answer(1L, expires = 999L) }, "1", { 1_000_000L })
        stale.refresh()?.join()
        assertNull(stale.message.value)
    }
}
