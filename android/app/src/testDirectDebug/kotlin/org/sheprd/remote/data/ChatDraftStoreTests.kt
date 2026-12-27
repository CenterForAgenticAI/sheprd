package org.sheprd.remote.data

import android.app.Application
import android.net.Uri
import java.io.File
import javax.crypto.KeyGenerator
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.model.DraftContext
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.chat.ChatDraft
import org.sheprd.remote.ui.chat.ChatDraftMap

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ChatDraftStoreTests {
    @get:Rule val folder = TemporaryFolder()
    private val secret = KeyGenerator.getInstance("AES").generateKey()
    private val dispatcher = StandardTestDispatcher()
    private val scope = TestScope(dispatcher)
    private val pane = PaneKey("mac", "p1")
    private val photo = Uri.parse("content://picker/1")
    private val saved get() = File(folder.root, "saved").listFiles().orEmpty()

    @Before fun main() = Dispatchers.setMain(dispatcher)
    @After fun reset() = Dispatchers.resetMain()

    private fun disk(key: javax.crypto.SecretKey = secret) =
        ChatDraftDisk(File(folder.root, "saved"), File(folder.root, "restored")) { key }

    /** A new process: nothing in memory, the same files. */
    private fun launch(read: suspend (Uri) -> ByteArray = { byteArrayOf(1, 2, 3) }) =
        ChatDraftMap().also { ChatDraftStore(disk(), scope.backgroundScope, it, read).start() }

    @Test fun wordsContextAndPicturesSurviveARestart() = scope.runTest {
        val item = DraftContext("mac", "w", "epoch", DraftContext.Kind.TERMINAL, "Tests", "mac", text = "failed")
        launch().update(pane) { ChatDraft("half a message", listOf(photo), listOf(item)) }
        runCurrent()
        testScheduler.advanceTimeBy(501)
        runCurrent()
        assertFalse(saved.any { "half a message" in it.readText() })

        // The picker's grant is gone, so only the copy can bring the picture back.
        val next = launch { error("no grant") }
        runCurrent()
        assertEquals("half a message", next[pane].text)
        assertEquals(listOf(item), next[pane].context)
        assertArrayEquals(byteArrayOf(1, 2, 3), File(next[pane].images.single().path!!).readBytes())

        // Editing a restored draft keeps its picture through another restart.
        next.update(pane) { it.copy(text = "whole message") }
        testScheduler.advanceTimeBy(501)
        runCurrent()
        val third = launch()
        runCurrent()
        assertEquals("whole message", third[pane].text)
        assertEquals(1, third[pane].images.size)
    }

    @Test fun aSentDraftIsRemovedAtOnceWithItsPictures() = scope.runTest {
        val drafts = launch()
        runCurrent()
        drafts.update(pane) { ChatDraft("send me", listOf(photo)) }
        testScheduler.advanceTimeBy(501)
        runCurrent()
        assertEquals(2, saved.size)
        drafts.clear(pane)
        runCurrent()
        assertEquals(0, saved.size)
    }

    @Test fun wordsAreSavedWhileAPictureIsStillRead() = scope.runTest {
        val slow = CompletableDeferred<ByteArray>()
        launch { slow.await() }.update(pane) { ChatDraft("words", listOf(photo)) }
        runCurrent()
        testScheduler.advanceTimeBy(501)
        runCurrent()
        val next = launch()
        runCurrent()
        assertEquals(ChatDraft("words"), next[pane])
    }

    @Test fun aFailedSaveOrRemovalIsTriedAgainOnFlush() = scope.runTest {
        var locked = true
        val drafts = ChatDraftMap()
        val disk = ChatDraftDisk(File(folder.root, "saved"), File(folder.root, "restored")) {
            check(!locked) { "Keystore unavailable" }
            secret
        }
        val store = ChatDraftStore(disk, backgroundScope, drafts) { error("no pictures") }
        store.start()
        runCurrent()
        drafts.update(pane) { ChatDraft("words") }
        testScheduler.advanceTimeBy(501)
        runCurrent()
        assertEquals(0, saved.size)
        locked = false
        store.flush()
        runCurrent()
        assertEquals("words", disk().load().getValue(pane).text)

        // A folder that refuses the removal of a sent draft.
        val folder = saved.single().parentFile!!
        assertTrue(folder.setWritable(false))
        try {
            drafts.clear(pane)
            runCurrent()
            assertEquals(1, saved.size)
        } finally {
            folder.setWritable(true)
        }
        store.flush()
        runCurrent()
        assertEquals(0, saved.size)
    }

    @Test fun aFailedPictureIsTriedAgainOnFlushButNotWhileTyping() = scope.runTest {
        var reads = 0
        var offline = true
        val drafts = ChatDraftMap()
        val store = ChatDraftStore(disk(), backgroundScope, drafts) {
            reads += 1
            check(!offline) { "provider unavailable" }
            byteArrayOf(7)
        }
        store.start()
        runCurrent()
        for (text in listOf("a", "ab", "abc")) {
            drafts.update(pane) { ChatDraft(text, listOf(photo)) }
            testScheduler.advanceTimeBy(501)
            runCurrent()
        }
        assertEquals(1, reads)
        offline = false
        store.flush()
        runCurrent()
        assertEquals(2, reads)
        val next = launch()
        runCurrent()
        assertEquals("abc", next[pane].text)
        assertEquals(1, next[pane].images.size)
    }

    @Test fun forgettingAComputerRemovesItsRestoredPictures() = scope.runTest {
        disk().run {
            copy(pane, photo, byteArrayOf(1))
            save(pane, ChatDraft("words", listOf(photo)))
        }
        val drafts = launch()
        runCurrent()
        val restored = File(drafts[pane].images.single().path!!)
        assertTrue(restored.exists())
        drafts.forget("mac")
        runCurrent()
        assertFalse(restored.exists())
        assertEquals(0, saved.size)
    }

    @Test fun forgettingAComputerRemovesPicturesOfDraftsItCannotRead() {
        disk().run {
            copy(pane, photo, byteArrayOf(1))
            save(pane, ChatDraft("words", listOf(photo)))
        }
        val other = disk(KeyGenerator.getInstance("AES").generateKey())
        assertTrue(other.load().isEmpty())
        assertEquals(2, saved.size)
        other.forget("mac")
        assertEquals(0, saved.size)
    }

    @Test fun aFailedPurgeIsTriedAgainOnFlush() = scope.runTest {
        disk().save(pane, ChatDraft("words"))
        val drafts = ChatDraftMap()
        val store = ChatDraftStore(disk(), backgroundScope, drafts) { error("no pictures") }
        store.start()
        runCurrent()
        val folder = saved.single().parentFile!!
        assertTrue(folder.setWritable(false))
        try {
            drafts.forget("mac")
            runCurrent()
            assertEquals(1, saved.size)
        } finally {
            folder.setWritable(true)
        }
        store.flush()
        runCurrent()
        assertEquals(0, saved.size)
    }

    @Test fun typingBeforeTheRestoreWins() = scope.runTest {
        disk().save(pane, ChatDraft("old"))
        val other = PaneKey("mac", "p2")
        disk().save(other, ChatDraft("other"))
        val drafts = launch()
        drafts.update(pane) { it.copy(text = "new") }
        runCurrent()
        assertEquals("new", drafts[pane].text)
        assertEquals("other", drafts[other].text)
    }

    @Test fun forgettingAComputerRemovesOnlyItsDrafts() = scope.runTest {
        val studio = PaneKey("studio", "p1")
        disk().save(pane, ChatDraft("mac"))
        disk().save(studio, ChatDraft("studio"))
        val drafts = launch()
        drafts.forget("mac")
        runCurrent()
        assertTrue(drafts[pane].isEmpty)
        assertEquals("studio", drafts[studio].text)
        assertEquals(setOf(studio), disk().load().keys)
    }

    @Test fun anUnreadableDraftStaysOnDiskAndOldOnesAreTrimmed() {
        disk().save(pane, ChatDraft("kept"))
        assertTrue(disk(KeyGenerator.getInstance("AES").generateKey()).load().isEmpty())
        assertEquals("kept", disk().load().getValue(pane).text)
        saved.single().setLastModified(1_000)
        repeat(ChatDraftDisk.MAX_DRAFTS) { disk().save(PaneKey("mac", "n$it"), ChatDraft("n$it")) }
        val left = disk().load()
        assertEquals(ChatDraftDisk.MAX_DRAFTS, left.size)
        assertFalse(pane in left)
    }
}
