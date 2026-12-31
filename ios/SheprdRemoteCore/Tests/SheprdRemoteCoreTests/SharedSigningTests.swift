import Foundation
import Testing
@testable import SheprdRemoteCore

@Test func aComputersSharedKeyIsRead() throws {
    let body = Data(#"{"public":"ssh-ed25519 AAAA a","holds":true,"mode":{"approval":"ask","updated_ms":7}}"#.utf8)
    let shared = try JSONDecoder().decode(SharedSigning.self, from: body)
    #expect(shared == SharedSigning(public: "ssh-ed25519 AAAA a", holds: true, mode: SigningMode(.ask, updatedMs: 7)))
    let none = Data(#"{"holds":false,"mode":{"approval":"at_once","updated_ms":0}}"#.utf8)
    let phone = Data(#"{"holds":false,"mode":{"approval":"phone","updated_ms":8},"signers":[{"name":"iPhone","key":"ecdsa-sha2-nistp256 AAAA"}]}"#.utf8)
    let signer = SigningDevice(name: "iPhone", key: "ecdsa-sha2-nistp256 AAAA")
    #expect(try JSONDecoder().decode(SharedSigning.self, from: phone) == SharedSigning(mode: SigningMode(.phone, updatedMs: 8), signers: [signer]))
    #expect(try JSONDecoder().decode(SharedSigning.self, from: none) == SharedSigning())
}

@Test func theLatestSigningChoiceWins() {
    let asks = SigningMode(.ask, updatedMs: 2)
    #expect(asks.latest(SigningMode(.atOnce, updatedMs: 1)) == asks)
    #expect(SigningMode(.atOnce, updatedMs: 2).latest(asks) == asks)
    #expect(asks.latest(SigningMode(.atOnce, updatedMs: 3)).approval == .atOnce)
}

@Test func aPublicKeyLineHasItsFingerprint() {
    #expect(SharedSigning.fingerprint("ssh-ed25519 AAAA a") == "SHA256:cJ6AyISHokEeHuTfufIqhhSS0gxHZRUMDHlKvXD4FHw")
    #expect(SharedSigning.fingerprint("nothing") == nil)
}
