package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class RowMarkdownTests {
    @Test
    fun codeLosesBackticks() {
        assertEquals(
            listOf(RowSpan("Rebuilt "), RowSpan("org.sheprd.remote.debug", code = true), RowSpan(" onto your Pixel")),
            RowMarkdown.spans("Rebuilt `org.sheprd.remote.debug` onto your Pixel"),
        )
    }

    @Test
    fun linkShowsItsLabel() {
        assertEquals(
            listOf(RowSpan("opened "), RowSpan("PR #2110", link = true), RowSpan(".")),
            RowMarkdown.spans("opened [PR #2110](https://github.com/sheprd-labs/sheprd/pull/2110)."),
        )
    }

    @Test
    fun linkCutShortKeepsItsLabel() {
        assertEquals(
            listOf(RowSpan("opened "), RowSpan("PR #2110", link = true)),
            RowMarkdown.spans("opened [PR #2110](https://github.com/sheprd-labs/sh"),
        )
    }

    @Test
    fun bareUrlIsALinkWithoutTrailingPunctuation() {
        assertEquals(
            listOf(RowSpan("see "), RowSpan("https://example.com/a", link = true), RowSpan(".")),
            RowMarkdown.spans("see https://example.com/a."),
        )
    }

    @Test
    fun emphasisNestsAndLosesMarks() {
        assertEquals(
            listOf(
                RowSpan("Restored "),
                RowSpan("Remote ", bold = true),
                RowSpan("Host", bold = true, italic = true),
                RowSpan(" now", bold = true),
                RowSpan(" plan"),
            ),
            RowMarkdown.spans("Restored **Remote *Host* now** plan"),
        )
    }

    @Test
    fun boldWrapsCode() {
        assertEquals(
            listOf(RowSpan("x", bold = true, code = true)),
            RowMarkdown.spans("**`x`**"),
        )
    }

    @Test
    fun loneMarksStayAsTyped() {
        for (text in listOf("2 * 3 * 4", "a **b", "snake_case_name", "__init__py", "it`s", "[x] done", "a [b] (c)", "#2090 fixed", "C# code")) {
            assertEquals(text, RowMarkdown.plain(text))
            assertEquals(1, RowMarkdown.spans(text).size)
        }
    }

    @Test
    fun flattenedHeadingLosesItsHashes() {
        assertEquals("Yes. Why now - see #2090", RowMarkdown.plain("Yes. ### Why now - see #2090"))
    }

    @Test
    fun pictureShowsItsCaption() {
        assertEquals("see shot here", RowMarkdown.plain("see ![shot](/tmp/a.png) here"))
    }
}
