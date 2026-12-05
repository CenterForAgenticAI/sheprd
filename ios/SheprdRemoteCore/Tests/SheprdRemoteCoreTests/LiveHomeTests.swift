import Foundation
import Testing
@testable import SheprdRemoteCore

/// `home_changes.json` is what the daemon sends after `home.json` once its
/// second workspace was renamed and one more agent waits
/// (`native/tests/changed_homes.rs`).
struct LiveHomeTests {
    @Test func aChangeReadsAsTheWholeHomeItMakes() throws {
        var live = LiveHome()
        guard case let .home(first) = try live.event(from: WireTests.fixture("home")) else {
            Issue.record("not home"); return
        }
        guard case let .home(home) = try live.event(from: WireTests.fixture("home_changes")) else {
            Issue.record("not home"); return
        }
        #expect(home.workspaces.map(\.id) == ["w1", "w2", "w3"])
        #expect(home.workspaces[1].label == "moltis (renamed)")
        #expect(home.workspaces[0] == first.workspaces[0])
        #expect(home.workspaces[2] == first.workspaces[2])
        #expect(home.waiting == first.waiting + 1)
    }

    /// Without a whole home first there is nothing to build on: the socket
    /// must close, and its next connection starts with one.
    @Test func aChangeWithoutAHomeIsLost() throws {
        var live = LiveHome()
        #expect(throws: LiveHomeLost.unknownWorkspace) {
            try live.event(from: WireTests.fixture("home_changes"))
        }
    }

    @Test func aChangeNamingAnUnknownWorkspaceIsLost() throws {
        let changes = try JSONDecoder().decode(HomeChanges.self, from: WireTests.fixture("home_changes"))
        guard case let .home(home) = try WireTests.event("home") else { Issue.record("not home"); return }
        var missing = changes
        missing.order.append("w9")
        #expect(missing.applied(to: home) == nil)
        #expect(changes.applied(to: home) != nil)
    }

    @Test func otherMessagesPassThrough() throws {
        var live = LiveHome()
        guard case .termScreen = try live.event(from: WireTests.fixture("term_screen")) else {
            Issue.record("not a screen"); return
        }
        #expect(throws: DecodingError.self) {
            try live.event(from: Data(#"{"type":"something_newer"}"#.utf8))
        }
    }
}
