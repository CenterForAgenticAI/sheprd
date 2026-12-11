package org.sheprd.remote.ui.chat

import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Semaphore
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipboardPicturesTests {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val slots = Semaphore(1)
    private val deleted = LinkedBlockingQueue<List<File>>()
    private val photo = File("photo")

    @After
    fun stop() = scope.cancel()

    private fun copy(timeoutMs: Long, copy: suspend (MutableList<File>) -> Unit): List<File> =
        runBlocking { copyOrAbandon(scope, slots, timeoutMs, { deleted.add(it) }, copy) }

    @Test
    fun `a finished copy keeps its files and frees its slot`() {
        repeat(2) { assertEquals(listOf(photo), copy(10_000) { it += photo }) }
        assertTrue(deleted.isEmpty())
    }

    @Test
    fun `a blocked read is given up on, and cleaned up when it ends`() {
        val blocked = CountDownLatch(1)
        try {
            assertThrows(IOException::class.java) {
                copy(50) {
                    it += photo
                    blocked.await()
                }
            }
            assertTrue("deleted while still being written", deleted.isEmpty())
            // The stuck read keeps its slot, so another cannot pile up behind it.
            assertThrows(IOException::class.java) { copy(10_000) { it += photo } }
        } finally {
            blocked.countDown()
        }
        assertEquals(listOf(photo), deleted.poll(10, TimeUnit.SECONDS))
    }

    @Test
    fun `a failed copy reports why and leaves no files`() {
        val error = assertThrows(IOException::class.java) {
            copy(10_000) {
                it += photo
                throw IOException("The copied photo is too large")
            }
        }
        assertEquals("The copied photo is too large", error.message)
        assertEquals(listOf(photo), deleted.poll(10, TimeUnit.SECONDS))
    }
}
