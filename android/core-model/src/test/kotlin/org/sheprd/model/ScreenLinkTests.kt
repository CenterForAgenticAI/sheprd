package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenLinkTests {
    private fun computer(device: String, fingerprint: String) =
        Computer(device, device, emptyList(), Fingerprint(fingerprint.padEnd(64, '0')))

    private val mac = computer("mac", "aaaaaaaaaaaaaaaa1")
    private val linux = computer("linux", "bbbbbbbbbbbbbbbb1")
    private val twin = computer("twin", "bbbbbbbbbbbbbbbb2")

    private fun opensOn(url: String, vararg computers: Computer): String? =
        ScreenLink.parse(url)!!.computer("mac", computers.toList())?.device

    @Test
    fun aLinkNamesAScreenByKindAndId() {
        assertEquals(ScreenLink(AgentScreen.Chat("wF9:p1")), ScreenLink.parse("sheprd://chat/wF9:p1"))
        assertEquals(ScreenLink(AgentScreen.Term("core:t7")), ScreenLink.parse("SHEPRD://term/core:t7"))
        assertEquals(ScreenLink(AgentScreen.Workspace("a/b c+d")), ScreenLink.parse("sheprd://workspace/a%2Fb%20c+d"))
        assertEquals(ScreenLink(AgentScreen.Changes("wF9")), ScreenLink.parse("sheprd://changes/wF9/"))
    }

    @Test
    fun anyOtherLinkNamesNoScreen() {
        for (url in listOf(
            "https://chat/wF9", "sheprd://chat", "sheprd://chat/", "sheprd://chat/a/b", "sheprd://settings/a",
            "sheprd://chat/t7?on=aaaaaaaaaaaaaaaa&on=bbbbbbbbbbbbbbbb",
            "sheprd://chat?pane=p1", "sheprd://chat/a b", "sheprd://file/0123abcd-0123-4567-89ab-0123456789ab-app.apk",
        )) {
            assertNull(url, ScreenLink.parse(url))
        }
    }

    @Test
    fun malformedEscapesStayInertWhenRenderingAReply() {
        for (url in listOf(
            "sheprd://chat/p?thread=%zz",
            "sheprd://chat/p?on=local&thread=%",
            "sheprd://chat/p?on=local&on=%zz",
            "sheprd://chat/p?%zz=local",
            "sheprd://chat/p%2?on=local",
        )) {
            assertNull(url, ScreenLink.parse(url))
            assertFalse(url, ReplyLink.opens(url))
        }
    }

    @Test
    fun itOpensOnTheChatsComputerUnlessItNamesAnotherPairedOne() {
        assertEquals("mac", opensOn("sheprd://chat/p1", mac, linux))
        assertEquals("linux", opensOn("sheprd://chat/p1?on=bbbbbbbbbbbbbbbb", mac, linux))
        assertEquals("linux", opensOn("sheprd://chat/p1?x=1&on=BBBBBBBBBBBBBBBB1", mac, linux, twin))
        // Unknown, ambiguous, too short, or empty: no computer, never the chat's own.
        assertNull(opensOn("sheprd://chat/p1?on=cccccccccccccccc", mac, linux))
        assertNull(opensOn("sheprd://chat/p1?on=bbbbbbbbbbbbbbbb", mac, linux, twin))
        assertNull(opensOn("sheprd://chat/p1?on=bbbbbbbb", mac, linux))
        assertNull(opensOn("sheprd://chat/p1?on=", mac, linux))
        assertNull(opensOn("sheprd://chat/p1?on", mac, linux))
    }

    @Test
    fun aReferenceNeverDowngradesAnInvalidOrPendingIdentity() {
        val id = "0123abcd-0123-4567-89ab-0123456789ab"
        val row = Home.ChatRow("p1", "t1", "private prompt")
        val live = Home.Summary(connected = true, epoch = "current", threadId = id)
        fun reference(summary: Home.Summary?) = ScreenLink.chatReference(row.copy(summary = summary), mac)
        assertNull(reference(null))
        assertNull(reference(live.copy(connected = false)))
        assertNull(reference(live.copy(threadId = "bad")))
        assertNull(reference(live.copy(epoch = null)))
        assertEquals("[Sheprd chat](sheprd://chat/p1?on=aaaaaaaaaaaaaaaa)", reference(live.copy(threadId = null)))
        val url = "sheprd://chat-thread/p1?on=aaaaaaaaaaaaaaaa&thread=$id"
        assertEquals("[Sheprd chat]($url)", reference(live))
        assertEquals(id, ScreenLink.parse(url)?.thread)
        assertNull(ScreenLink.parse(url.substringBefore("&thread")))
        assertNull(ScreenLink.parse(url.replace("chat-thread", "chat")))
        assertTrue(ScreenLink.matches(live, id, "current"))
        assertFalse(ScreenLink.matches(live, id, "reused"))
        assertFalse(ScreenLink.matches(live.copy(threadId = null), id, "current"))
    }

    @Test
    fun aWrittenLinkReadsBack() {
        val url = ScreenLink.write("chat", "a/b é?", linux.fingerprint)
        assertEquals("sheprd://chat/a%2Fb%20%C3%A9%3F?on=bbbbbbbbbbbbbbbb", url)
        assertEquals(ScreenLink(AgentScreen.Chat("a/b é?"), "bbbbbbbbbbbbbbbb"), ScreenLink.parse(url))
        assertTrue(ReplyLink.opens(url))
    }
}
