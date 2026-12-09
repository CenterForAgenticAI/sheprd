import Testing
@testable import SheprdRemoteCore

/// Agent rows draw inline Markdown without its marks, like Android's
/// `RowMarkdownTests`.
@Suite struct RowMarkdownTests {
    @Test func codeLosesBackticks() {
        #expect(RowMarkdown.spans("Rebuilt `org.sheprd.remote.debug` onto your Pixel") == [
            RowSpan("Rebuilt "), RowSpan("org.sheprd.remote.debug", code: true), RowSpan(" onto your Pixel"),
        ])
    }

    @Test func linkShowsItsLabel() {
        #expect(RowMarkdown.spans("opened [PR #2110](https://github.com/sheprd-labs/sheprd/pull/2110).") == [
            RowSpan("opened "), RowSpan("PR #2110", link: true), RowSpan("."),
        ])
    }

    @Test func linkCutShortKeepsItsLabel() {
        #expect(RowMarkdown.spans("opened [PR #2110](https://github.com/sheprd-labs/sh") == [
            RowSpan("opened "), RowSpan("PR #2110", link: true),
        ])
    }

    @Test func bareURLIsALinkWithoutTrailingPunctuation() {
        #expect(RowMarkdown.spans("see https://example.com/a.") == [
            RowSpan("see "), RowSpan("https://example.com/a", link: true), RowSpan("."),
        ])
    }

    @Test func emphasisNestsAndLosesMarks() {
        #expect(RowMarkdown.spans("Restored **Remote *Host* now** plan") == [
            RowSpan("Restored "),
            RowSpan("Remote ", bold: true),
            RowSpan("Host", bold: true, italic: true),
            RowSpan(" now", bold: true),
            RowSpan(" plan"),
        ])
    }

    @Test func boldWrapsCode() {
        #expect(RowMarkdown.spans("**`x`**") == [RowSpan("x", bold: true, code: true)])
    }

    @Test(arguments: ["2 * 3 * 4", "a **b", "snake_case_name", "__init__py", "it`s", "[x] done", "a [b] (c)", "#2090 fixed", "C# code"])
    func loneMarksStayAsTyped(_ text: String) {
        #expect(RowMarkdown.plain(text) == text)
        #expect(RowMarkdown.spans(text).count == 1)
    }

    @Test func flattenedHeadingLosesItsHashes() {
        #expect(RowMarkdown.plain("Yes. ### Why now - see #2090") == "Yes. Why now - see #2090")
    }

    @Test func escapedMarksStayLiteral() {
        #expect(RowMarkdown.spans(#"match \*glob\* and \`x\`"#) == [RowSpan("match *glob* and `x`")])
    }

    @Test func codeInsideBoldKeepsTheBoldWhole() {
        #expect(RowMarkdown.spans("**use `**` here**") == [
            RowSpan("use ", bold: true), RowSpan("**", bold: true, code: true), RowSpan(" here", bold: true),
        ])
    }

    @Test func linkTargetKeepsItsParentheses() {
        #expect(RowMarkdown.spans("see [Wiki](https://en.wikipedia.org/wiki/Foo_(bar)) now") == [
            RowSpan("see "), RowSpan("Wiki", link: true), RowSpan(" now"),
        ])
    }

    @Test func linkTargetKeepsEscapedParentheses() {
        #expect(RowMarkdown.spans(#"[doc](https://example.com/a\(b) next"#) == [RowSpan("doc", link: true), RowSpan(" next")])
    }

    @Test func longTextIsCutToWhatARowShows() {
        let spans = RowMarkdown.spans(String(repeating: "[", count: 16_000))
        #expect(spans.map(\.text).joined() == String(repeating: "[", count: RowMarkdown.maxCharacters) + "…")
    }

    @Test func pictureShowsItsCaption() {
        #expect(RowMarkdown.plain("see ![shot](/tmp/a.png) here") == "see shot here")
    }
}
