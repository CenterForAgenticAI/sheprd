import Testing
@testable import SheprdRemoteCore

@Suite struct HTMLFenceTests {
    @Test func recognizesHTMLFencesOnly() {
        #expect(HTMLFence.isHTML("html"))
        #expect(HTMLFence.isHTML("HTML"))
        #expect(!HTMLFence.isHTML("htm"))
        #expect(!HTMLFence.isHTML(nil))
    }

    @Test func policyGoesAfterTheDoctype() {
        let out = HTMLFence.sandboxed("<!doctype html><html><head><style>a{}</style></head></html>")
        #expect(out.hasPrefix("<!doctype html><meta http-equiv=\"Content-Security-Policy\""))
        #expect(out.hasSuffix("<html><head><style>a{}</style></head></html>"))
        // WebRTC goes before any of the page's own scripts.
        let script = out.range(of: HTMLFence.offlineScript)
        #expect(script != nil && script!.upperBound <= out.range(of: "<html>")!.lowerBound)
    }

    @Test func policyGoesFirstWithoutADoctype() {
        let out = HTMLFence.sandboxed("<div>hi</div>")
        #expect(out.hasPrefix("<meta http-equiv=\"Content-Security-Policy\""))
        #expect(out.hasSuffix("<div>hi</div>"))
    }

    @Test func policyGoesFirstBeforeAnOddDoctype() {
        // A quoted `>` must not let the policy land inside the doctype.
        let page = "<!DOCTYPE html SYSTEM 'x>y'><img src=\"https://example.com/pixel\">"
        #expect(HTMLFence.sandboxed(page).hasPrefix("<meta http-equiv=\"Content-Security-Policy\""))
    }

    @Test func titleSearchStaysLinearWithoutAClose() {
        #expect(HTMLFence.title(String(repeating: "<title>", count: 100_000)) == nil)
    }

    @Test func readsAFoldedTitle() {
        #expect(HTMLFence.title("<html><head><TITLE>\n Session \n screen </title></head>") == "Session screen")
        #expect(HTMLFence.title("<html><body>no title</body></html>") == nil)
        #expect(HTMLFence.title("<title>  </title>") == nil)
    }

    @Test func largeFencesAreNotPreviewed() {
        #expect(HTMLFence.previewable(String(repeating: "x", count: HTMLFence.maxPage)))
        #expect(!HTMLFence.previewable(String(repeating: "x", count: HTMLFence.maxPage + 1)))
    }

    @Test func labelsSizes() {
        #expect(HTMLFence.sizeLabel("hello") == "5 B")
        #expect(HTMLFence.sizeLabel(String(repeating: "x", count: 12 * 1024)) == "12 KB")
    }
}
