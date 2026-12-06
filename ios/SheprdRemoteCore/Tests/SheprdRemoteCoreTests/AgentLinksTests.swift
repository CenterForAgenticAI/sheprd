import Foundation
import Testing
@testable import SheprdRemoteCore

/// `sheprd phone links` and `retry`: how this app reaches its computers,
/// cut to fit the live socket.
struct AgentLinksTests {
    private static func link(_ name: String, _ status: LinkStatus, lines: Int = 12) -> AgentLink {
        let attempts = (0..<6).map { AgentAttempt(address: "100.84.59.\($0)", kind: "Tailscale", attempt: .failed("Timed out")) }
        let log = (0..<lines).map { "12:00:0\($0 % 10) offline(reason: \"No address answered (6 tried)\") and more words" }
        return AgentLink(name: name, device: "dev-\(name)", status: status, attempts: attempts, log: log)
    }

    @Test func aBigListDropsLogsThenOnlineTriesThenComputers() throws {
        let offline = Self.link("m4max", .offline(reason: "No address answered (6 tried)"))
        let online = Self.link("studio", .online(origin: "https://100.97.196.42:7443"))
        let fitted = AgentLink.fit([offline, online, online, online, online, online, online, online])
        #expect(try JSONEncoder().encode(fitted).count <= AgentLink.maxBytes)
        #expect(fitted.allSatisfy { $0.log.isEmpty })
        #expect(fitted.first?.reason == "No address answered (6 tried)")
        #expect(fitted.dropFirst().allSatisfy { $0.attempts.isEmpty })
        #expect(fitted.first?.attempts.count == 6)
    }

    @Test func oneComputerKeepsItsLog() {
        let fitted = AgentLink.fit([Self.link("m4max", .offline(reason: "No address answered (6 tried)"), lines: 20)])
        #expect(fitted.first?.log.count == AgentLink.maxLogLines)
        #expect(fitted.first?.attempts.count == 6)
    }

    @Test func namesMatchTheDeviceIdOrTheNameInAnyCase() {
        #expect(AgentLink.named("M4MAX", name: "m4max", device: "abc"))
        #expect(AgentLink.named("abc", name: "m4max", device: "abc"))
        #expect(!AgentLink.named("m4", name: "m4max", device: "abc"))
    }

    @Test func linksRetryAndAComputerPageDecode() throws {
        let decode = { (json: String) in try JSONDecoder().decode(LiveEvent.self, from: Data(json.utf8)) }
        #expect(try decode(#"{"type":"drive","id":1,"command":"links"}"#) == .drive(id: 1, command: .links(computer: nil)))
        #expect(try decode(#"{"type":"drive","id":2,"command":"links","computer":"m4max"}"#) == .drive(id: 2, command: .links(computer: "m4max")))
        #expect(try decode(#"{"type":"drive","id":3,"command":"retry"}"#) == .drive(id: 3, command: .retry(computer: nil)))
        #expect(try decode(#"{"type":"drive","id":4,"command":"open","to":{"screen":"computer","computer":"m4max"}}"#)
            == .drive(id: 4, command: .open(.computer("m4max"))))
    }

    @Test func theAnswerUsesTheComputersNames() throws {
        let relay = try #require(RelayEndpoint("relay.example"))
        let link = AgentLink(
            name: "m4max", device: "d1", status: .relayBanned(relay),
            seen: Date(timeIntervalSince1970: 2),
            attempts: [AgentAttempt(address: "10.0.0.19", kind: "Local network", attempt: nil)]
        )
        let message = LiveRequest.driven(id: 7, outcome: .links([link]))
        let json = try #require(String(data: JSONEncoder().encode(message), encoding: .utf8))
        #expect(json.contains(#""outcome":"links""#))
        #expect(json.contains(#""status":"relay_banned""#))
        #expect(json.contains(#""seen_ms":2000"#))
        #expect(!json.contains(#""result""#))
        #expect(!json.contains(#""log""#))
    }

    @Test func theLogKeepsTheLatestLines() {
        var log = LinkLog()
        for index in 0..<20 { log.add("line \(index)") }
        #expect(log.lines.count == AgentLink.maxLogLines)
        #expect(log.lines.last?.hasSuffix("line 19") == true)
    }
}

/// Another computer's agents learn how each kind of address fared, never
/// where that computer is.
struct AgentLinksRedactionTests {
    @Test func anotherComputersLinkKeepsOnlyKindsAndResults() throws {
        let link = AgentLink(
            name: "m4max", device: "d1", status: .online(origin: "https://100.84.59.116:7443"),
            address: "100.84.59.116",
            attempts: [AgentAttempt(address: "10.0.0.19", kind: "Local network", attempt: .failed("Refused"))],
            log: ["12:00:00 100.84.59.116: timed out"]
        ).redacted()
        let json = try #require(String(data: JSONEncoder().encode(link), encoding: .utf8))
        #expect(!json.contains("10.0.0.19") && !json.contains("100.84") && !json.contains("d1"))
        #expect(link.address == "direct")
        #expect(link.attempts.first?.kind == "Local network")
        #expect(link.attempts.first?.reason == "Refused")
        #expect(link.log.isEmpty)
    }

    @Test func freeTextReasonsBecomeFixedWords() throws {
        let relay = try #require(RelayEndpoint("relay.example"))
        let banned = AgentLink(
            name: "m4max", device: "d1", status: .relayBanned(relay),
            attempts: [AgentAttempt(address: "h", kind: "Tailscale", attempt: .failed("Could not reach m4max.local"))]
        ).redacted()
        #expect(banned.reason == "A relay banned this phone's network address")
        #expect(banned.attempts.first?.reason == "Failed")
        let offline = AgentLink(name: "m4max", device: "d1", status: .offline(reason: "The connection to 10.0.0.19 failed")).redacted()
        #expect(offline.reason == "Connection failed")
        let closed = AgentLink(name: "m4max", device: "d1", status: .offline(reason: "The connection closed")).redacted()
        #expect(closed.reason == "The connection closed")
        let tried = AgentLink(name: "m4max", device: "d1", status: .offline(reason: "No address answered (5 tried)")).redacted()
        #expect(tried.reason == "No address answered (5 tried)")
        let enriched = AgentLink(name: "m4max", device: "d1", status: .offline(reason: "No address answered (5 tried): 10.0.0.19")).redacted()
        #expect(enriched.reason == "Connection failed")
    }
}
