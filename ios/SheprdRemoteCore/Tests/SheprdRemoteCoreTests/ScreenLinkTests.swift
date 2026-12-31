import Foundation
import Testing
@testable import SheprdRemoteCore

/// The links an agent writes to a screen of a paired computer.
struct ScreenLinkTests {
    private func screen(_ text: String) throws -> AgentScreen? {
        ScreenLink.screen(try #require(URL(string: text)))
    }

    @Test func readsEachKind() throws {
        #expect(try screen("sheprd://chat/wF9:p1") == .chat(pane: "wF9:p1"))
        #expect(try screen("sheprd://term/wF9:p2") == .term(pane: "wF9:p2"))
        #expect(try screen("sheprd://workspace/wF9") == .workspace("wF9"))
        #expect(try screen("sheprd://changes/wF9") == .changes(workspace: "wF9"))
        #expect(try screen("SHEPRD://Workspace/wF9") == .workspace("wF9"))
        #expect(try screen("sheprd://term/w%201") == .term(pane: "w 1"))
        #expect(try screen("sheprd://term/%2512") == .term(pane: "%12"))
        #expect(try screen("sheprd://chat/wF9:p1?on=ABCDEF0123456789") == .chat(pane: "wF9:p1"))
    }

    @Test func opensOnTheChatsComputerUnlessItNamesAnother() throws {
        let start = "ABCDEF0123456789"
        let computers = try [
            ("mini", "1" + start.dropFirst()), ("studio", start), ("twin", "00000000000000001"), ("other", "00000000000000002"),
        ].map { device, hex in
            let full = hex + String(repeating: "0", count: 64 - hex.count)
            return Computer(
                device: device, name: device, origins: [], fingerprint: try #require(Fingerprint(full)),
                keyKind: .software, keyData: Data()
            )
        }
        func device(_ query: String) throws -> String? {
            ScreenLink.device(try #require(URL(string: "sheprd://chat/p\(query)")), own: "mini", among: computers)
        }
        #expect(try device("") == "mini")
        #expect(try device("?x=1") == "mini")
        #expect(try device("?on=\(start)") == "studio")
        #expect(try device("?on=\(start.lowercased())00") == "studio")
        #expect(try device("?on=00000000000000001") == "twin")
        for refused in [
            "?on=", "?on", "?on=studio", "?on=\(start.dropLast())", "?on=FFFFFFFFFFFFFFFF",
            "?on=0000000000000000", "?on=\(start)&on=\(start)", "?on=\(start)%20",
        ] {
            #expect(try device(refused) == nil, "\(refused)")
        }
    }

    @Test func copiedChatFollowsTheThreadAcrossHostsAndRefusesReuse() throws {
        let computer = Computer(
            device: "studio", name: "Studio", origins: [],
            fingerprint: try #require(Fingerprint(String(repeating: "A", count: 64))),
            keyKind: .software, keyData: Data()
        )
        let id = "0123abcd-0123-4567-89ab-0123456789ab"
        let thread = try #require(UUID(uuidString: id))
        let epoch = UUID()
        var summary = Home.Summary(connected: true, status: .idle, question: nil, questions: 0,
                                   lastText: nil, turnStartedMs: nil, usagePercent: nil)
        summary.epoch = epoch.uuidString
        summary.firstPrompt = "Private prompt"
        func copy(_ summary: Home.Summary?) -> String? {
            ScreenLink.chatReference(pane: "a/b", computer: computer, summary: summary)
        }
        #expect(copy(nil) == nil)
        #expect(copy(summary) == "[Sheprd chat](sheprd://chat/a%2Fb?on=AAAAAAAAAAAAAAAA)")
        summary.threadID = "bad"
        #expect(copy(summary) == nil)
        summary.threadID = id
        summary.epoch = nil
        #expect(copy(summary) == nil)
        summary.epoch = epoch.uuidString
        #expect(copy(summary) == "[Sheprd chat](sheprd://chat-thread/a%2Fb?on=AAAAAAAAAAAAAAAA&thread=\(id))")
        let selection = ScreenLink.ChatSelection(pane: "a/b", computer: computer, summary: summary)
        #expect(selection.reference(on: computer, current: summary) == copy(summary))
        #expect(selection.reference(on: computer, current: nil) == nil)
        var reused = summary
        reused.epoch = UUID().uuidString
        #expect(selection.reference(on: computer, current: reused) == nil)
        reused = summary
        reused.threadID = nil
        #expect(selection.reference(on: computer, current: reused) == nil)
        let other = Computer(
            device: "other", name: "Studio", origins: [], fingerprint: computer.fingerprint,
            keyKind: .software, keyData: Data()
        )
        #expect(selection.reference(on: other, current: summary) == nil)
        let link = "sheprd://chat-thread/core:t7?on=ssh:studio&thread=\(id)"
        let url = try #require(URL(string: link))
        let row: ScreenLink.Candidate = (summary, "studio", "core:0a1b2c3d-7437")
        let found = ScreenLink.destination(url, own: "other", among: [computer], chats: [row])
        #expect(found?.device == "studio")
        #expect(found?.screen == .chat(pane: row.pane))
        #expect(found?.thread == thread)
        #expect(ScreenLink.matches(summary, thread: thread, epoch: epoch))
        #expect(!ScreenLink.matches(summary, thread: thread, epoch: UUID()))
        #expect(!ScreenLink.matches(summary, thread: UUID(), epoch: epoch))
        #expect(ScreenLink.destination(url, own: "other", among: [computer], chats: [row, row]) == nil)
        summary.connected = false
        #expect(copy(summary) == nil)
        let stale: ScreenLink.Candidate = (summary, "studio", "core:t7")
        #expect(ScreenLink.destination(url, own: "other", among: [computer], chats: [stale]) == nil)
        for invalid in [
            "sheprd://chat-thread/p?on=BBBBBBBBBBBBBBBB&thread=\(id)",
            "sheprd://chat-thread/p?on=local", "sheprd://chat/p?on=local&thread=\(id)",
            "\(link)&thread=\(id)", "\(link)&on=local",
        ] {
            let invalidURL = try #require(URL(string: invalid))
            #expect(ScreenLink.destination(invalidURL, own: "studio", among: [computer], chats: [row]) == nil)
        }
    }

    @Test func refusesAnythingElse() throws {
        for text in [
            "https://x.dev/workspace/wF9",
            "herdr-remote://chat?id=1&pane=p",
            "sheprd://settings/push",
            "sheprd://new_workspace/x",
            "sheprd://workspace",
            "sheprd://workspace/",
            "sheprd://workspace/a/b",
        ] {
            #expect(try screen(text) == nil, "\(text)")
        }
    }

    @Test func namesATmuxTerminalAsTheDesktopDoes() {
        let address = "tmux-0123abcd-0123-4567-89ab-0123456789ab"
        let listed = "tmux:\(address)"
        #expect(ScreenLink.pane(listed, isNamed: "core:\(address)"))
        #expect(ScreenLink.pane(listed, isNamed: listed))
        #expect(!ScreenLink.pane(listed, isNamed: address))
        #expect(!ScreenLink.pane(listed, isNamed: "core:\(address.dropLast())c"))
        #expect(!ScreenLink.pane("tmux:tmux-invalid", isNamed: "core:tmux-invalid"))
    }

    @Test func namesACoreTerminalAsTheDesktopDoes() {
        // `t7` is 74 37 in hex; 0a1b2c3d is the boot's tag.
        #expect(ScreenLink.pane("core:0a1b2c3d-7437", isNamed: "core:t7"))
        #expect(ScreenLink.pane("core:0a1b2c3d-74313364", isNamed: "t13d"))
        #expect(!ScreenLink.pane("core:0a1b2c3d-74313364", isNamed: "t13D"))
        #expect(!ScreenLink.pane("core:0a1b2c3d-7031", isNamed: "p1"))
        #expect(ScreenLink.pane("core:0a1b2c3d-7437", isNamed: "core:0a1b2c3d-7437"))
        #expect(ScreenLink.pane("wF9:p1", isNamed: "wF9:p1"))
        #expect(!ScreenLink.pane("core:0a1b2c3d-7438", isNamed: "core:t7"))
        #expect(!ScreenLink.pane("core:0a1b2c3d-7437", isNamed: "core:"))
        #expect(!ScreenLink.pane("core:zz-7437", isNamed: "core:t7"))
        #expect(!ScreenLink.pane("wF9:7437", isNamed: "core:t7"))
    }
}
