import Foundation
import Testing
@testable import SheprdRemoteCore

/// The share screen reads the daemon's `web::share` answers as it writes them.
@Suite struct SessionShareTests {
    @Test func aChoiceIsSentInTheDaemonsNames() throws {
        let choice = SessionShare.Choice(mode: .static, history: .all, includeTools: true,
                                         card: .activity, lifetimeSecs: 900, cardToken: "t")
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(choice)) as? [String: Any]
        #expect(json?["mode"] as? String == "static")
        #expect(json?["history"] as? String == "all")
        #expect(json?["include_tools"] as? Bool == true)
        #expect(json?["card"] as? String == "activity")
        #expect(json?["lifetime_secs"] as? Int == 900)
        #expect(json?["card_token"] as? String == "t")
    }

    @Test func aNewChoiceAsksForTheTranscriptCard() {
        #expect(SessionShare.Choice().card == .transcript)
    }

    @Test func anOverviewReadsWithAndWithoutNewerFields() throws {
        let body = """
        {"relay": null, "static_share_max_secs": 3600, "active": [
          {"share": "6f1c1c55-8f6e-4a43-9a52-0d1a3e8b2f10", "pane": "p1", "mode": "static",
           "history": "all", "include_tools": false, "created_ms": 1000, "expires_ms": 3601000,
           "grants": 0, "relay": "https://relay.example", "card": "transcript", "viewers": 0},
          {"share": "1b7a0b5e-0c35-4c7e-8a2a-3c4b5d6e7f80", "pane": "p1", "history": "all",
           "include_tools": true, "created_ms": 1, "expires_ms": 2, "grants": 1,
           "relay": "https://relay.example"}
        ]}
        """
        let overview = try JSONDecoder().decode(SessionShare.Overview.self, from: Data(body.utf8))
        #expect(overview.relay == nil)
        #expect(overview.staticShareMaxSecs == 3600)
        #expect(overview.active.map(\.mode) == [.static, .live])
        #expect(overview.active.map(\.viewers) == [0, 0])
        #expect(overview.active.map(\.card) == [.transcript, .none])
        #expect(overview.active[0].expires == Date(timeIntervalSince1970: 3601))
    }

    @Test func staticLifetimesRespectRelayMaximum() {
        #expect(SessionShare.staticLifetimes(maxSecs: 3600) == [300, 900, 1800, 3600])
        #expect(SessionShare.staticLifetimes(maxSecs: 86_400) == [900, 3600, 21_600, 86_400])
        #expect(SessionShare.staticLifetimes(maxSecs: 1200) == [300, 900, 1200])
        #expect(SessionShare.staticLifetimes(maxSecs: 0) == [])
    }

    @Test func aPreviewAndALinkRead() throws {
        let preview = """
        {"entries": [{"role": "user", "text": "hi"}, {"role": "agent", "text": "hello"}],
         "truncated": false, "total_entries": 2,
         "card": {"png": "AAEC", "width": 1200, "height": 630, "token": "abc"}}
        """
        let decoded = try JSONDecoder().decode(SessionShare.Preview.self, from: Data(preview.utf8))
        #expect(decoded.entries.map(\.role) == [.user, .agent])
        #expect(decoded.card?.token == "abc")
        #expect(decoded.card?.data == Data([0, 1, 2]))

        let created = """
        {"share": {"share": "6f1c1c55-8f6e-4a43-9a52-0d1a3e8b2f10", "pane": "p1", "history": "from_now",
           "include_tools": false, "created_ms": 1, "expires_ms": 2, "grants": 1,
           "relay": "https://relay.example", "card": "none", "viewers": 0},
         "grant": "1b7a0b5e-0c35-4c7e-8a2a-3c4b5d6e7f80", "link": "https://relay.example/share/x#s"}
        """
        let link = try JSONDecoder().decode(SessionShare.Created.self, from: Data(created.utf8))
        #expect(link.link == "https://relay.example/share/x#s")
    }

    @Test func aCardTokenIsUsableOnceAndExpiresBeforeDaemonTtl() {
        let fetched = Date(timeIntervalSince1970: 1_000)
        var approval = SessionShare.CardApproval(token: "tok-1", fetchedAt: fetched)
        #expect(approval.usableToken(at: fetched) == "tok-1")
        #expect(approval.usableToken(at: fetched.addingTimeInterval(SessionShare.cardTokenLifetime - 1)) == "tok-1")
        #expect(approval.usableToken(at: fetched.addingTimeInterval(SessionShare.cardTokenLifetime)) == nil)

        approval.consumed = true
        #expect(approval.usableToken(at: fetched) == nil)

        let empty = SessionShare.CardApproval(token: "", fetchedAt: fetched)
        #expect(empty.usableToken(at: fetched) == nil)
    }
}
