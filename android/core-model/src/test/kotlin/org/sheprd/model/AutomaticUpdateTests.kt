package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AutomaticUpdateTests {
    @Test
    fun `the library's answer reads as an update`() {
        val update = AutomaticUpdate.read(
            """{"ok":{"update":{"kind":"pull_requests","headline":"#7: A check failed","news":[
                {"subject":"acme/app#7","url":"https://github.com/acme/app/pull/7","items":["A check failed"]}]}}}""",
        )!!
        assertEquals("Pull request update", update.name)
        assertEquals("https://github.com/acme/app/pull/7", update.url)
        assertEquals(listOf("A check failed"), update.news.single().items)
    }

    @Test
    fun `a CPU update is its own kind`() {
        val update = AutomaticUpdate.read(
            """{"ok":{"update":{"kind":"cpu","headline":"CPU load is now 31%","news":[
                {"subject":"CPU load is now 31%","url":null,"items":[]}]}}}""",
        )!!
        assertEquals("CPU update", update.name)
        assertNull(update.url)
    }

    @Test
    fun `a memory update is its own kind`() {
        val update = AutomaticUpdate.read(
            """{"ok":{"update":{"kind":"memory","headline":"Memory use is now 55%","news":[
                {"subject":"Memory use is now 55%","url":null,"items":[]}]}}}""",
        )!!
        assertEquals("Memory update", update.name)
    }

    @Test
    fun `a disk space update is its own kind`() {
        val update = AutomaticUpdate.read(
            """{"ok":{"update":{"kind":"disk","headline":"Free disk space is now 62 GB","news":[
                {"subject":"Free disk space is now 62 GB","url":null,"items":[]}]}}}""",
        )!!
        assertEquals("Disk space update", update.name)
    }

    @Test
    fun `a move update is its own kind`() {
        val update = AutomaticUpdate.read(
            """{"ok":{"update":{"kind":"move","headline":"Moved to Build box from Mac","news":[
                {"subject":"Moved to Build box from Mac","url":null,"items":[]}]}}}""",
        )!!
        assertEquals("Move update", update.name)
    }

    @Test
    fun `other text and errors are not updates`() {
        assertNull(AutomaticUpdate.read("""{"ok":{"update":null}}"""))
        assertNull(AutomaticUpdate.read("""{"error":{"kind":"unavailable","message":"no library"}}"""))
    }

    @Test
    fun `a guest's queued prompt keeps its sender`() {
        val queued = SheprdJson.decodeFromString<Queued>("""{"id":"q","text":"hi","guest":{"name":"Bob","tool":"tma"}}""")
        assertEquals(Guest("Bob", "tma"), queued.guest)
    }
}
