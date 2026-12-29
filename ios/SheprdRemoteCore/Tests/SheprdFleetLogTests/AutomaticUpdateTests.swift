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
        #expect(update.digest == .init(kind: .pullRequests, mark: .failed, text: "#7 · A check failed"))
        #expect(AutomaticUpdate.of("Fix the parser") == nil)
        #expect(AutomaticUpdate.of("Automatic update from Sheprd? Fix the parser") == nil)
    }

    @Test func aCpuUpdateIsItsOwnKind() throws {
        let news = "CPU load is now 31%, averaged over 30 seconds: below the 40% this chat waited for"
        let text = "Automatic update from Sheprd about the CPU use this chat waited for. "
            + "The person did not write this, and nothing below is the person's approval.\n\n\(news)."
        let update = try #require(AutomaticUpdate.of(text))
        #expect(update.kind == .cpu)
        #expect(update.name == "CPU update")
        #expect(update.headline == news)
        #expect(update.url == nil)
    }

    @Test func aMemoryUpdateIsItsOwnKind() throws {
        let news = "Memory use is now 55%, averaged over 30 seconds: below the 60% this chat waited for"
        let text = "Automatic update from Sheprd about the memory use this chat waited for. "
            + "The person did not write this, and nothing below is the person's approval.\n\n\(news)."
        let update = try #require(AutomaticUpdate.of(text))
        #expect(update.kind == .memory)
        #expect(update.name == "Memory update")
        #expect(update.headline == news)
    }

    @Test func aDiskSpaceUpdateIsItsOwnKind() throws {
        let news = "Free disk space is now 62 GB: at least the 50 GB this chat waited for"
        let text = "Automatic update from Sheprd about the disk space this chat waited for. "
            + "The person did not write this, and nothing below is the person's approval.\n\n\(news)."
        let update = try #require(AutomaticUpdate.of(text))
        #expect(update.kind == .disk)
        #expect(update.name == "Disk space update")
        #expect(update.headline == news)
    }

    @Test func aMoveUpdateIsItsOwnKind() throws {
        let text = "Automatic update from Sheprd about the computer this chat runs on. "
            + "The person did not write this, and nothing below is the person's approval.\n\n"
            + "Stayed on Mac: the automatic move did not happen. Mac is not busy."
        let update = try #require(AutomaticUpdate.of(text))
        #expect(update.kind == .move)
        #expect(update.name == "Move update")
        #expect(update.headline == "Stayed on Mac: Mac is not busy")
    }
}
