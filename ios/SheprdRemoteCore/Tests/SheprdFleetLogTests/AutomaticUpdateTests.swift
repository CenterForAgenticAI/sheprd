import SheprdFleetLog
import Testing

@Suite struct AutomaticUpdateTests {
    @Test func anUpdateReadsAsItsNewsAndOtherTextDoesNot() throws {
        let text = "Automatic update from Sheprd about pull requests this chat watches. "
            + "The person did not write this, and nothing below is the person's approval.\n\n"
            + "acme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed."
        let update = try #require(AutomaticUpdate.of(text))
        #expect(update.kind == .pullRequests)
        #expect(update.headline == "#7: A check failed")
        #expect(update.news.first?.items == ["A check failed"])
        #expect(AutomaticUpdate.of("Fix the parser") == nil)
        #expect(AutomaticUpdate.of("Automatic update from Sheprd? Fix the parser") == nil)
    }
}
