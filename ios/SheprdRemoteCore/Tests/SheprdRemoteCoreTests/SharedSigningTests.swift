import Foundation
import Testing
@testable import SheprdRemoteCore

@Test func aComputersSharedKeyIsRead() throws {
    let body = Data(#"{"public":"ssh-ed25519 AAAA a","holds":true,"mode":{"confirm":true,"updated_ms":7}}"#.utf8)
    let shared = try JSONDecoder().decode(SharedSigning.self, from: body)
    #expect(shared == SharedSigning(public: "ssh-ed25519 AAAA a", holds: true, mode: SigningMode(confirm: true, updatedMs: 7)))
    let none = Data(#"{"holds":false,"mode":{"confirm":false,"updated_ms":0}}"#.utf8)
    #expect(try JSONDecoder().decode(SharedSigning.self, from: none) == SharedSigning())
}

@Test func theLatestSigningChoiceWins() {
    let asks = SigningMode(confirm: true, updatedMs: 2)
    #expect(asks.latest(SigningMode(confirm: false, updatedMs: 1)) == asks)
    #expect(SigningMode(confirm: false, updatedMs: 2).latest(asks) == asks)
    #expect(asks.latest(SigningMode(confirm: false, updatedMs: 3)).confirm == false)
}

@Test func aPublicKeyLineHasItsFingerprint() {
    #expect(SharedSigning.fingerprint("ssh-ed25519 AAAA a") == "SHA256:cJ6AyISHokEeHuTfufIqhhSS0gxHZRUMDHlKvXD4FHw")
    #expect(SharedSigning.fingerprint("nothing") == nil)
}
