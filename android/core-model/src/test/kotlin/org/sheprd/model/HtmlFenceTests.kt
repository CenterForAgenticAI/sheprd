package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HtmlFenceTests {
    @Test
    fun recognizesHtmlFencesOnly() {
        assertTrue(HtmlFence.isHtml("html"))
        assertTrue(HtmlFence.isHtml("HTML"))
        assertFalse(HtmlFence.isHtml("htm"))
        assertFalse(HtmlFence.isHtml(null))
    }

    @Test
    fun policyGoesAfterTheDoctype() {
        val page = "<!doctype html><html><head><style>a{}</style></head></html>"
        val out = HtmlFence.sandboxed(page)
        assertTrue(out.startsWith("<!doctype html><meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(out.endsWith("<html><head><style>a{}</style></head></html>"))
        // WebRTC goes before any of the page's own scripts.
        assertTrue(out.indexOf(HtmlFence.OFFLINE_SCRIPT) in 0 until out.indexOf("<html>"))
    }

    @Test
    fun policyGoesFirstWithoutADoctype() {
        val out = HtmlFence.sandboxed("<div>hi</div>")
        assertTrue(out.startsWith("<meta http-equiv=\"Content-Security-Policy\""))
        assertTrue(out.endsWith("<div>hi</div>"))
    }

    @Test
    fun policyGoesFirstBeforeAnOddDoctype() {
        // A quoted `>` must not let the policy land inside the doctype.
        val page = "<!DOCTYPE html SYSTEM 'x>y'><img src=\"https://example.com/pixel\">"
        assertTrue(HtmlFence.sandboxed(page).startsWith("<meta http-equiv=\"Content-Security-Policy\""))
    }

    @Test
    fun titleSearchStaysLinearWithoutAClose() {
        val page = "<title>".repeat(100_000)
        assertNull(HtmlFence.title(page))
    }

    @Test
    fun readsAFoldedTitle() {
        assertEquals("Session screen", HtmlFence.title("<html><head><TITLE>\n Session \n screen </title></head>"))
        assertNull(HtmlFence.title("<html><body>no title</body></html>"))
        assertNull(HtmlFence.title("<title>  </title>"))
    }

    @Test
    fun largeFencesAreNotPreviewed() {
        assertTrue(HtmlFence.previewable("x".repeat(HtmlFence.MAX_PAGE)))
        assertFalse(HtmlFence.previewable("x".repeat(HtmlFence.MAX_PAGE + 1)))
    }

    @Test
    fun labelsSizes() {
        assertEquals("5 B", HtmlFence.sizeLabel("hello"))
        assertEquals("12 KB", HtmlFence.sizeLabel("x".repeat(12 * 1024)))
    }
}
