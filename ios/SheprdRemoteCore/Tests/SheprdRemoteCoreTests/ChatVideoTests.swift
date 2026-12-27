import Foundation
@testable import SheprdRemoteCore
import Testing

struct ChatVideoTests {
    @Test func desktopCardReachesThePlayerInAnExistingReply() throws {
        let text = "[Sheprd-Wiggle.mp4](</Users/me/Movies/Sheprd-Wiggle.mp4>)\n\nA silent loop."
        let entries = [Entry(id: 139, kind: .agent(text: text))]
        let rows = ChatTurns.rows(from: [entries[...]], latestTurnId: 139, filter: .init())
        guard case let .agentMessage(id, _, message) = rows.first?.kind,
              case let .markdown(blocks) = message.parts.first else {
            Issue.record("Video was flattened to a plain text cell")
            return
        }
        #expect(id == 139)
        #expect(blocks.compactMap(ChatVideo.init).map(\.name) == ["Sheprd-Wiggle.mp4"])
        guard case .markdownBlock(.paragraph("A silent loop.")) = rows.last?.kind else {
            Issue.record("The following paragraph lost its text cell")
            return
        }
    }

    @Test func filesAndSignedWebVideos() throws {
        #expect(VideoSource.isFile("folder/screen capture.M4V"))
        #expect(!VideoSource.isFile("folder.mp4/notes.txt"))
        for link in ["https://example.org/clip.MP4?token=value#t=4", "https://example.org/live.m3u8"] {
            let url = try #require(URL(string: link))
            #expect(VideoSource.isStream(url))
            #expect(InlineMarkdown.attributed(link).runs.first?.link == url)
        }
        let shared = "sheprd://file/07e1c5d1-fbf4-5408-a41e-c08ed978d184-demo.mp4"
        #expect(InlineMarkdown.attributed(shared).runs.first?.link?.absoluteString == shared)
        for link in ["file:///clip.mov", "https://user@host/a.mp4", "https://host/watch?file=a.mp4", "https://host/video"] {
            let url = try #require(URL(string: link))
            #expect(!VideoSource.isStream(url))
        }
    }

    @Test func onlyStandaloneLocalMoviesQualify() {
        for text in ["[web](https://example.org/a.mp4)", "[share](//host/a.mov)", "[doc](/a.pdf)",
                     "[a](/a.mp4) and [b](/b.mp4)", "[a](/a b.mp4)", "[a](/a.mp4 b)", "![picture](/a.png)", "~~~\n[a](/a.mp4)\n~~~"] {
            #expect(MarkdownBlock.parse(text).compactMap(ChatVideo.init).isEmpty)
        }
        #expect(ChatVideo(.paragraph("[watch](/tmp/movie.MOV)"))?.name == "movie.MOV")
    }

    @Test func lookupIdentifiesTheChatAndReply() throws {
        let video = try #require(ChatVideo(.paragraph("[demo](</tmp/a clip.mp4>)")))
        let epoch = UUID()
        let request = try #require(video.request(pane: "core:a", epoch: epoch, entry: 139))
        let data = try JSONEncoder().encode(request)
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["pane"] as? String == "core:a")
        #expect(json["epoch"] as? String == epoch.uuidString)
        #expect(json["entry"] as? Int == 139)
        #expect(json["path"] as? String == "/tmp/a clip.mp4")
    }

    @Test func labelsAndTitlesNameTheVideo() throws {
        let titled = try #require(ChatVideo(.paragraph(#"[Simple \_tour\_](</tmp/a clip.mp4> "36 scenes")"#)))
        #expect(titled.title == "Simple _tour_")
        #expect(titled.detail == "36 scenes")
        #expect(titled.name == "a clip.mp4")
        let picture = try #require(ChatVideo(.paragraph("![Tour](/tmp/tour.mov 'Two takes')")))
        #expect(picture.title == "Tour" && picture.detail == "Two takes")
        #expect(ChatVideo(.paragraph("[](/tmp/tour.mov)"))?.title == "tour.mov")
    }

    @Test func aPublishedCopyNeedsNoLookup() throws {
        let link = "sheprd://file/07e1c5d1-fbf4-5408-a41e-c08ed978d184-demo.mp4"
        let video = try #require(ChatVideo(.paragraph("[Watch](\(link))")))
        guard case let .shared(file) = video.source else { Issue.record("Not a published copy"); return }
        #expect(file.filename == "demo.mp4")
        #expect(video.request(pane: "a", epoch: UUID(), entry: 1) == nil)
        #expect(ChatVideo(.paragraph("[App](\(link.replacingOccurrences(of: ".mp4", with: ".ipa")))")) == nil)
    }

    @Test func rangesAndTimes() {
        let range = ByteRange(contentRange: "bytes 2-5/160000")
        #expect(range?.start == 2 && range?.last == 5 && range?.total == 160_000)
        for bad in ["bytes */10", "bytes 5-2/10", "bytes 0-10/10", "items 0-1/10", "bytes 0-1/*", ""] {
            #expect(ByteRange(contentRange: bad) == nil, "\(bad)")
        }
        #expect(ByteRange.header(0..<2) == "bytes=0-1")
        #expect([0, 5.9, 475.3, 3729, .nan].map(VideoTime.text) == ["0:00", "0:05", "7:55", "1:02:09", "0:00"])
    }
}
