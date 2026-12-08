package org.sheprd.remote.ui.chat

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Author
import org.sheprd.model.ChatImage
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.NoticeLevel
import java.util.Base64

class ChatPicturesTest {
    private val png = byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 1, 2, 3)
    private val image = ChatImage(Base64.getEncoder().encodeToString(png), "image/png")

    private fun picture(id: Long, author: Author = Author.AGENT, caption: String? = null) =
        Entry(id, EntryKind.Image(author, image, caption))

    private fun prompt(id: Long, text: String) = Entry(id, EntryKind.User(text))

    private fun notice(id: Long, text: String) = Entry(id, EntryKind.NoticeEntry(level = NoticeLevel.INFO, text = text))

    @Test
    fun imageEntriesBecomePictureRowsInPlace() {
        val entries = listOf(
            prompt(1, "show me"),
            notice(2, "before"),
            picture(3, caption = "Chart\nRequests per second"),
            notice(4, "after"),
        )
        val rows = flattenChatTurns(entries, promptsOnly = false)
        assertEquals(
            listOf("p:1", "n:1:0", "img:3", "n:1:2"),
            rows.map { it.key },
        )
        val row = rows[2] as ChatListItem.PictureRow
        assertEquals(3L, row.picture.entryId)
        assertEquals(Author.AGENT, row.picture.author)
        assertEquals("picture", row.contentType)
    }

    @Test
    fun promptsOnlyKeepsThePersonsOwnPictures() {
        val entries = listOf(
            prompt(1, "look at this"),
            picture(2, author = Author.USER),
            picture(3, author = Author.AGENT),
            notice(4, "hidden"),
        )
        val rows = flattenChatTurns(entries, promptsOnly = true)
        assertEquals(listOf("p:1", "img:2"), rows.map { it.key })
    }

    @Test
    fun galleryListsEveryPictureInOrder() {
        val entries = listOf(
            picture(1),
            prompt(2, "again"),
            picture(3, author = Author.USER),
            notice(4, "x"),
            picture(5),
        )
        val pictures = chatPictures(flattenChatTurns(entries, promptsOnly = false))
        assertEquals(listOf(1L, 3L, 5L), pictures.map { it.entryId })
    }

    @Test
    fun otherEntriesAreNotPictures() {
        assertNull(ChatPicture.from(prompt(1, "hi")))
        assertNull(ChatPicture.from(notice(2, "hi")))
    }

    @Test
    fun captionSplitsIntoTitleAndDetail() {
        val full = ChatPicture.from(picture(1, caption = "  Chart \n Requests per second\nover a day "))!!
        assertEquals("Chart", full.title)
        assertEquals("Requests per second\nover a day", full.detail)

        val single = ChatPicture.from(picture(2, caption = "Only a title"))!!
        assertEquals("Only a title", single.title)
        assertNull(single.detail)

        val blank = ChatPicture.from(picture(3, caption = "   "))!!
        assertNull(blank.caption)
        assertNull(blank.title)
        assertNull(blank.detail)
    }

    @Test
    fun decodableMimeTypes() {
        for (type in listOf("image/png", "image/jpeg", "image/webp", "image/gif", "IMAGE/PNG", "image/png; q=1")) {
            assertTrue(type, PictureDecoding.isDecodable(type))
        }
        for (type in listOf("image/svg+xml", "text/plain", "application/octet-stream", "")) {
            assertFalse(type, PictureDecoding.isDecodable(type))
        }
    }

    @Test
    fun bytesDecodeBase64AndRejectBadInput() {
        assertArrayEquals(png, PictureDecoding.bytes(image))
        // Line-wrapped base64, as some encoders write it.
        val wrapped = Base64.getMimeEncoder(4, "\r\n".toByteArray()).encodeToString(png)
        assertArrayEquals(png, PictureDecoding.bytes(ChatImage(wrapped, "image/png")))
        assertNull(PictureDecoding.bytes(ChatImage("not base64 ***", "image/png")))
        assertNull(PictureDecoding.bytes(ChatImage("", "image/png")))
        assertNull(PictureDecoding.bytes(image.copy(mimeType = "image/svg+xml")))
    }

    @Test
    fun sampleSizeKeepsTheLongestSideAtLeastTheTarget() {
        assertEquals(1, PictureDecoding.sampleSize(800, 600, 1080))
        assertEquals(1, PictureDecoding.sampleSize(2000, 1000, 1080))
        assertEquals(2, PictureDecoding.sampleSize(2160, 1000, 1080))
        assertEquals(4, PictureDecoding.sampleSize(1000, 4400, 1080))
        assertEquals(8, PictureDecoding.sampleSize(12000, 9000, 1080))
        assertEquals(1, PictureDecoding.sampleSize(0, 0, 1080))
    }

    @Test
    fun fittedSizeBoundsTheLongestSide() {
        assertEquals(800 to 600, PictureDecoding.fittedSize(800, 600, 1080))
        assertEquals(1080 to 540, PictureDecoding.fittedSize(2000, 1000, 1080))
        assertEquals(270 to 1080, PictureDecoding.fittedSize(1000, 4000, 1080))
        assertEquals(1 to 1080, PictureDecoding.fittedSize(1, 5000, 1080))
    }

    @Test
    fun markdownPictureLinksAreFound() {
        val text = "see ![Chart](/tmp/chart.png) here"
        assertEquals(text.indexOf(')'), PictureDecoding.imageLinkEnd(text, 4))
        assertEquals(-1, PictureDecoding.imageLinkEnd(text, 0))
        assertEquals(-1, PictureDecoding.imageLinkEnd("![no target]()", 0))
        assertEquals(-1, PictureDecoding.imageLinkEnd("![unclosed](/a.png", 0))
        assertEquals(-1, PictureDecoding.imageLinkEnd("![just brackets]", 0))
    }
}
