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
    fun fittedSizeBoundsTheLongestSide() {
        assertEquals(800 to 600, PictureDecoding.fittedSize(800, 600, 1080))
        assertEquals(1080 to 540, PictureDecoding.fittedSize(2000, 1000, 1080))
        assertEquals(270 to 1080, PictureDecoding.fittedSize(1000, 4000, 1080))
        assertEquals(1 to 1080, PictureDecoding.fittedSize(1, 5000, 1080))
        // A crafted picture claiming huge dimensions still decodes small.
        assertEquals(2560 to 2560, PictureDecoding.fittedSize(5119, 5119, 2560))
    }

    @Test
    fun markdownPictureLinksAreFound() {
        val text = "see ![Chart](/tmp/chart.png) here"
        val link = PictureLink.at(text, 4)!!
        assertEquals(text.indexOf(')'), link.end)
        assertEquals("Chart", link.caption)
        assertEquals("/tmp/chart.png", link.target)
        assertNull(PictureLink.at(text, 0))
        assertNull(PictureLink.at("![no target]()", 0))
        assertNull(PictureLink.at("![unclosed](/a.png", 0))
        assertNull(PictureLink.at("![just brackets]", 0))
        assertNull(PictureLink.at("![two\nlines](/a.png)", 0))
    }

    @Test
    fun pictureLinkTargetsKeepParenthesesTitlesAndAngles() {
        val parens = "![Shot](shot(1).png) after"
        assertEquals("shot(1).png", PictureLink.at(parens, 0)!!.target)
        assertEquals(parens.indexOf(") after"), PictureLink.at(parens, 0)!!.end)
        val titled = "![Revenue](/r.png \"Revenue (USD)\")"
        assertEquals(titled.lastIndex, PictureLink.at(titled, 0)!!.end)
        assertEquals("/r.png", PictureLink.at(titled, 0)!!.target)
        assertEquals("/a b.png", PictureLink.at("![A](</a b.png>)", 0)!!.target)
        // An apostrophe in a path opens no title.
        val apostrophes = "![First](/tmp/it's-first.png) between ![Second](/tmp/it's-second.png)"
        val first = PictureLink.at(apostrophes, 0)!!
        assertEquals("/tmp/it's-first.png", first.target)
        assertEquals(apostrophes.indexOf(") between"), first.end)
        assertEquals("/a(b).png", PictureLink.at("![A](/a\\(b\\).png)", 0)!!.target.replace("\\", ""))
    }

    @Test
    fun onlyLocalPictureLinksAreLocal() {
        for (target in listOf("/tmp/a.png", "shots/a.png", "file:///tmp/a.png", "C:\\shots\\a.png")) {
            assertTrue(target, PictureLink.at("![a]($target)", 0)!!.isLocal)
        }
        for (target in listOf("https://example.com/a.png", "http://x/a.png", "data:image/png;base64,AAAA")) {
            assertFalse(target, PictureLink.at("![a]($target)", 0)!!.isLocal)
        }
    }

    @Test
    fun oversizedPictureDataIsRejected() {
        val huge = ChatImage("A".repeat(ChatImage.MAX_DATA + 4), "image/png")
        assertNull(PictureDecoding.bytes(huge))
    }
}
