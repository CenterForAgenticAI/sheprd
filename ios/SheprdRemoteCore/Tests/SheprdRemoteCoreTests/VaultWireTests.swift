import Foundation
import Testing
@testable import SheprdRemoteCore

/// The vault's phone API (`Fixtures/vault/wire-v1.json`), which the daemon
/// and Android check against the same bodies.
struct VaultWireTests {
    static func fixture() throws -> [String: Any] {
        let url = try #require(Bundle.module.url(forResource: "Fixtures/vault/wire-v1", withExtension: "json"))
        return try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    /// One example body, as the bytes a computer or the phone sends.
    static func body(_ name: String) throws -> Data {
        let section = try #require(try fixture()[name])
        return try JSONSerialization.data(withJSONObject: section)
    }

    static func decode<T: Decodable>(_ type: T.Type, _ name: String) throws -> T {
        try JSONDecoder().decode(type, from: body(name))
    }

    /// Encodes `value` and checks it is the fixture's body, as JSON values
    /// rather than bytes, so key order and spacing do not count.
    static func expectEncodes(_ value: some Encodable, as name: String) throws {
        let encoded = try JSONSerialization.jsonObject(with: JSONEncoder().encode(value)) as? NSDictionary
        let expected = try JSONSerialization.jsonObject(with: body(name)) as? NSDictionary
        #expect(encoded != nil)
        #expect(encoded == expected)
    }

    @Test func decodesRequests() throws {
        let requests = try Self.decode(VaultRequestsResponse.self, "requests_response").requests
        #expect(requests.count == 2)
        let first = try #require(requests.first)
        #expect(first.id == "rq-7d1c9e2a4b6f0835")
        #expect(first.pane == "p-12")
        #expect(first.workspace == "w3")
        #expect(first.computer == "Studio")
        #expect(first.worktree == "/home/user/code/app")
        #expect(first.repository == "https://github.com/org/app")
        #expect(first.key == "STRIPE_TEST_KEY")
        #expect(first.dest == "env-file:.env.test.local")
        #expect(first.title == "Provide STRIPE_TEST_KEY")
        #expect(first.reason == "Run webhook tests")
        #expect(first.source == .chat)
        #expect(first.created == 1_765_200_000)
        #expect(first.target == .workspace("w3"))
        let second = requests[1]
        #expect(second.workspace == nil && second.worktree == nil && second.repository == nil)
        #expect(second.source == .command)
        #expect(second.reason.isEmpty)
        #expect(second.target == .computer)
    }

    @Test func decodesAndEncodesTheDeliverRequest() throws {
        let request = try Self.decode(VaultDeliverRequest.self, "deliver_request")
        #expect(request.items.count == 3)
        #expect(request.items[0].request == "rq-7d1c9e2a4b6f0835")
        #expect(request.items[0].value.text == "not-a-real-secret")
        #expect(request.items[1].allowTracked)
        #expect(request.items[1].value.text.contains("\n"))
        #expect(request.items[2].target == .computer)
        #expect(!request.items[2].allowTracked)
        try Self.expectEncodes(request, as: "deliver_request")
    }

    @Test func answeringARequestUsesItsKeyTargetAndDestination() throws {
        let request = try #require(try Self.decode(VaultRequestsResponse.self, "requests_response").requests.first)
        let item = VaultDeliverItem(answering: request, value: VaultSecret("not-a-real-secret"))
        let fixture = try Self.decode(VaultDeliverRequest.self, "deliver_request")
        #expect(item == fixture.items[0])
    }

    @Test func decodesDeliverReceipts() throws {
        let receipts = try Self.decode(VaultDeliverResponse.self, "deliver_response").receipts
        #expect(receipts.map(\.status) == [.written, .refused, .written])
        #expect(receipts[0].generation == 4)
        #expect(receipts[0].summary?.contains("STRIPE_TEST_KEY") == true)
        #expect(receipts[1].reason == .outsideRoot)
        #expect(receipts[1].generation == nil)
        #expect(receipts[2].generation == 1)
    }

    @Test func decodesAndEncodesTheRemoveRequest() throws {
        let request = try Self.decode(VaultRemoveRequest.self, "remove_request")
        #expect(request.items.map(\.generation) == [4, 1])
        #expect(request.items[0].target == .workspace("w3"))
        try Self.expectEncodes(request, as: "remove_request")
    }

    @Test func decodesRemoveReceiptsAndHeld() throws {
        let receipts = try Self.decode(VaultRemoveResponse.self, "remove_response").receipts
        #expect(receipts.map(\.status) == [.removed, .superseded])
        let held = try Self.decode(VaultHeldResponse.self, "held_response").held
        #expect(held.count == 2)
        #expect(held[0].worktree == "/home/user/code/app")
        #expect(held[0].written == 1_765_200_200)
        #expect(held[1].target == .computer)
        #expect(held[1].worktree == nil)
    }

    @Test func knowsEveryWordOfTheFixture() throws {
        let enums = try #require(try Self.fixture()["enums"] as? [String: [String]])
        for word in try #require(enums["source"]) {
            #expect(VaultRequestSource(rawValue: word) != .other(word))
            #expect(VaultRequestSource(rawValue: word).rawValue == word)
        }
        for word in try #require(enums["deliver_status"]) {
            #expect(VaultDeliverStatus(rawValue: word) != .other(word))
        }
        for word in try #require(enums["refusal"]) {
            #expect(VaultRefusal(rawValue: word) != .other(word))
            #expect(VaultRefusal(rawValue: word).rawValue == word)
        }
        for word in try #require(enums["remove_status"]) {
            #expect(VaultRemoveStatus(rawValue: word) != .other(word))
        }
    }

    @Test func keepsWordsItDoesNotKnow() throws {
        let data = Data(#"{"name":"K","status":"queued","reason":"rate_limited"}"#.utf8)
        let receipt = try JSONDecoder().decode(VaultDeliverReceipt.self, from: data)
        #expect(receipt.status == .other("queued"))
        #expect(receipt.reason == .other("rate_limited"))
    }

    @Test func refusesAnUnknownTarget() {
        let data = Data(#"{"kind":"galaxy"}"#.utf8)
        #expect(throws: DecodingError.self) { try JSONDecoder().decode(VaultTarget.self, from: data) }
    }

    @Test func aDeliveryNeverPrintsItsValue() {
        let item = VaultDeliverItem(name: "K", value: VaultSecret("not-a-real-secret"), target: .computer, dest: "env")
        #expect(!String(describing: item).contains("not-a-real-secret"))
        #expect(!String(reflecting: item).contains("not-a-real-secret"))
    }
}
