import SheprdRemoteCore
import SheprdTerminal
import XCTest
@testable import SheprdRemote

/// Two iPad windows on one terminal with the Labs renderer: both stay live
/// on the one attach the computer allows. And what the recorder keeps.
@MainActor
final class TermSharedPaneTests: XCTestCase {
    /// A computer that records what it is asked and says what it is told.
    private actor Computer {
        private(set) var sent: [LiveRequest] = []
        private var events: AsyncThrowingStream<LiveEvent, Error>.Continuation?

        func open() -> LiveConnection {
            let (stream, continuation) = AsyncThrowingStream.makeStream(of: LiveEvent.self)
            events = continuation
            return LiveConnection(events: stream, send: { await self.took($0) }, close: { continuation.finish() })
        }

        private func took(_ request: LiveRequest) { sent.append(request) }
        func say(_ seq: UInt64, _ text: String, paint: TermSize? = nil) {
            events?.yield(.termBytes(TermBytes(pane: "core:t1", seq: seq, reset: paint != nil, data: Data(text.utf8),
                                               columns: paint?.cols, rows: paint?.rows)))
        }
    }

    private func wait(_ done: () async -> Bool) async throws {
        for _ in 0..<400 {
            if await done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("timed out")
    }

    private func shows(_ session: TermLiveSession, _ text: String) -> Bool {
        session.emulator.frame(force: true)?.changed[0]?.text.hasPrefix(text) == true
    }

    func testBothWindowsStayLive() async throws {
        try XCTSkipUnless(TermEmulator.isAvailable, "libghostty-vt is not built")
        let computer = Computer()
        let link = ComputerLink(fingerprint: "AB", origins: ["https://lan"], io: LinkIO(
            ping: { _ in "AB" }, session: { _ in "token" }, connect: { _, _ in await computer.open() }
        ))
        await link.start()
        let key = PaneKey(device: "AB", pane: "core:t1")
        let wide = TermSize(cols: 100, rows: 30), narrow = TermSize(cols: 50, rows: 40), both = TermSize(cols: 50, rows: 30)

        let first = try XCTUnwrap(TermLiveSession(key: key, link: link, size: wide))
        try await wait { await computer.sent == [.termAttach(pane: "core:t1", size: wide)] }
        await computer.say(5, "alone", paint: wide)
        try await wait { first.phase == .live && self.shows(first, "alone") }

        let second = try XCTUnwrap(TermLiveSession(key: key, link: link, size: narrow))
        try await wait { await computer.sent.last == .termAttach(pane: "core:t1", size: both) }
        XCTAssertEqual(second.phase, .waiting)
        await computer.say(10, "paint", paint: both)
        await computer.say(15, "\rboth!")
        try await wait { self.shows(first, "both!") && self.shows(second, "both!") }
        XCTAssertEqual(first.phase, .live)
        XCTAssertEqual(second.phase, .live)
        XCTAssertEqual(first.grid, both)
        XCTAssertEqual(second.grid, both)
        try await wait { await computer.sent.last == .termAck(pane: "core:t1", seq: 15) }

        // One closes; the other goes on, at its own size again.
        second.detach()
        try await wait { await computer.sent.last == .termAttach(pane: "core:t1", size: wide) }
        await computer.say(20, "again", paint: wide)
        try await wait { self.shows(first, "again") }
        XCTAssertEqual(first.phase, .live)
        first.detach()
        try await wait { await computer.sent.last == .termDetach(pane: "core:t1") }
        await link.stop()
    }

    func testMemoryTestCountsPayloadBytesIncludingToolOutput() throws {
        let entries = try JSONDecoder().decode([Entry].self, from: Data("""
        [
          {"id":1,"kind":{"type":"user","text":"é"}},
          {"id":2,"kind":{"type":"image","author":"agent","image":{"mime_type":"image/png","data":"YWJj"}}},
          {"id":3,"kind":{"type":"tool","call_id":"id","title":"read","content":[
            {"type":"text","text":"ok"},
            {"type":"diff","path":"p","old":"ab","new":"def"},
            {"type":"image","image":{"mime_type":"image/png","data":"YWJjYQ=="}}
          ]}}
        ]
        """.utf8))
        let counts = TermMemoryTest.payload(entries)
        XCTAssertEqual(counts.text, 9)
        XCTAssertEqual(counts.images, 12)
    }

    func testMemoryTestCountsNoticeDetailsAndSavedReplies() throws {
        let entries = try JSONDecoder().decode([Entry].self, from: Data("""
        [
          {"id":1,"kind":{"type":"notice","level":"info","text":"Saved","details":"résumé","answers":[
            {"question":"Why?","answer":"速度"},
            {"question":"When?","answer":"Now"}
          ]}},
          {"id":2,"kind":{"type":"notice","level":"info","text":"Done"}}
        ]
        """.utf8))
        let counts = TermMemoryTest.payload(entries)
        XCTAssertEqual(counts.text, "SavedrésuméWhy?速度When?NowDone".utf8.count)
        XCTAssertEqual(counts.images, 0)
    }

    func testMemoryTestCountsTurnPatchesAndCaptionsAsText() throws {
        let entries = try JSONDecoder().decode([Entry].self, from: Data("""
        [
          {"id":1,"kind":{"type":"turn","duration_ms":10,"end":"done","patch":"+line"}},
          {"id":2,"kind":{"type":"turn","duration_ms":20,"end":"done"}},
          {"id":3,"kind":{"type":"image","author":"agent","caption":"图","image":{"mime_type":"image/png","data":"YWJj"}}}
        ]
        """.utf8))
        let counts = TermMemoryTest.payload(entries)
        XCTAssertEqual(counts.text, "+line图".utf8.count)
        XCTAssertEqual(counts.images, 4)
    }

    func testRestartingRecordingDiscardsAnInFlightMemoryTest() async throws {
        let recorder = TermRecorder()
        recorder.record(true)
        defer { recorder.record(false) }
        let (started, signal) = AsyncStream.makeStream(of: CheckedContinuation<Void, Never>.self)
        let old = try XCTUnwrap(recorder.startMemoryTest {
            await withCheckedContinuation { resume in
                signal.yield(resume)
                signal.finish()
            }
            return .init(chats: 9, text: 0, images: 0, panes: [(5, 1 << 20)])
        })
        var iterator = started.makeAsyncIterator()
        let pending = await iterator.next()
        let resume = try XCTUnwrap(pending)
        recorder.record(false)
        recorder.record(true)
        resume.resume()
        await old.value
        XCTAssertTrue(old.isCancelled)
        let summary = try XCTUnwrap(recorder.summary)
        XCTAssertFalse(summary.contains("Payload in"))
        XCTAssertFalse(summary.contains("Test with"))

        let fresh = try XCTUnwrap(recorder.startMemoryTest {
            .init(chats: 2, text: 0, images: 0, panes: [(1, 2 << 20)])
        })
        await fresh.value
        let updated = try XCTUnwrap(recorder.summary)
        XCTAssertTrue(updated.contains("Payload in 2 chats"))
        XCTAssertTrue(updated.contains("Test with 1 pane: 2.0 MB each"))
    }

    func testTheRecorderCountsAndNamesNothing() async throws {
        let recorder = TermRecorder()
        let key = PaneKey(device: "SECRET-MAC", pane: "secret:pane")
        let bytes = LiveEvent.termBytes(TermBytes(pane: "secret:pane", seq: 1, reset: false, data: Data("hunter2".utf8)))
        recorder.received(bytes, bytes: 100)
        XCTAssertNil(recorder.summary, "nothing is kept while off")

        recorder.record(true)
        recorder.opened(.bytes, key)
        recorder.received(bytes, bytes: 2048)
        recorder.received(.termUnsupported(pane: "secret:pane"), bytes: 999)
        recorder.pressed(in: key)
        XCTAssertNotNil(recorder.answered(.bytes, in: TermRecorder.name(key)))
        recorder.echoed(.bytes, after: 12)
        recorder.closed(.bytes, key)
        recorder.record(false)
        recorder.received(bytes, bytes: 4096)
        let summary = try XCTUnwrap(recorder.summary)
        XCTAssertTrue(summary.contains("Received: 2.0 KB in 1 messages"), summary)
        XCTAssertTrue(summary.contains("Key to glyph: p50 12.0"), summary)
        for secret in ["SECRET", "secret", "hunter2"] { XCTAssertFalse(summary.contains(secret), summary) }
    }

    func testAClosedTerminalIsForgottenWithItsLastView() {
        let recorder = TermRecorder()
        let key = PaneKey(device: "mac", pane: "pane"), name = TermRecorder.name(key)
        recorder.opened(.screen, key)
        recorder.opened(.bytes, key)
        XCTAssertEqual(recorder.followed, 1)
        recorder.closed(.bytes, key)
        XCTAssertEqual(recorder.followed, 1, "another window still shows it")
        recorder.record(true)
        recorder.pressed(in: key)
        XCTAssertNotNil(recorder.waiting(in: name))
        recorder.closed(.screen, key)
        XCTAssertEqual(recorder.followed, 0)
        recorder.record(false)
    }
}
