#if DEBUG
import CryptoKit
import Foundation
import SheprdRemoteCore

/// `-signingDemo key` and `confirm`: a shared key on made-up computers.
/// `phone`: this device signs instead; `setup`: it is about to.
extension SharedSigningStore {
    static var demo: String? {
        UserDefaults.standard.string(forKey: "signingDemo").flatMap { ["key", "confirm", "phone", "setup"].contains($0) ? $0 : nil }
    }

    func showDemo(_ devices: [String]) {
        let approval = Self.demo == "confirm" ? SigningApproval.ask : .atOnce
        let line = "ssh-ed25519 " + Data("a key of the demo".utf8).base64EncodedString() + " Sheprd agents"
        let shared = SharedSigning(public: line, holds: true, mode: SigningMode(approval, updatedMs: 1))
        if Self.demo == "phone" {
            let signers = ["iPhone", "iPad"].map { SigningDevice(name: $0, key: "ecdsa-sha2-nistp256 " + Data($0.utf8).base64EncodedString()) }
            let asks = SharedSigning(mode: SigningMode(.phone, updatedMs: 1), signers: signers)
            let demo = devices.enumerated().map { ($1, $0 == 1 ? Computer.known(shared) : .known(asks)) }
            return show(demo: Dictionary(uniqueKeysWithValues: demo), .phone)
        }
        let demo = devices.enumerated().map { ($1, $0 == 1 ? (Self.demo == "setup" ? Computer.offline : .unsupported) : .known(shared)) }
        show(demo: Dictionary(uniqueKeysWithValues: demo), approval)
    }
}

/// Commits to draw without a computer, for the simulator loop:
/// `-signingDemo checked`, `files` (its files listed), `doubtful`, `merge`
/// (of someone else's work) and `tag`. They
/// cannot be signed.
extension SigningStore {
    func showDemo() {
        guard let name = UserDefaults.standard.string(forKey: "signingDemo") else { return }
        if emails.isEmpty { emails = ["ada@example.com"] }
        if let demo = SharedSigningStore.demo {
            if demo == "phone" || demo == "setup" { show(demoKey: P256.Signing.PrivateKey().publicKey) }
            return
        }
        let doubtful = name == "doubtful"
        let who = doubtful ? "build-bot <bot@example.com>" : "Ada Example <ada@example.com>"
        let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
        // A tree of three files, each an empty one.
        let blob = Data([0xe6, 0x9d, 0xe2, 0x9b, 0xb2, 0xd1, 0xd6, 0x43, 0x4b, 0x8b, 0x29, 0xae, 0x77, 0x5a, 0xd8, 0xc2, 0xe4, 0x8c, 0x53, 0x91])
        let tree = ["pairing.rs", "redial.rs", "serve.rs", "tests.rs"].reduce(into: Data()) {
            $0 += Data("100644 \($1)\0".utf8) + blob
        }
        let id = doubtful ? empty : SigningProof.objectID("tree", tree)
        let merge = name == "merge"
        let parent = Data("tree \(SigningProof.objectID("tree", Data()))\n".utf8)
        let parents = merge ? "parent \(SigningProof.objectID("commit", parent))\nparent \(empty)\n" : ""
        let text = """
        tree \(id)
        \(parents)author \(merge ? "Grace Example <grace@example.com>" : who) 1765200000 +0100
        committer \(who) 1765200000 +0100

        fix(relay): retry a dropped pairing dial once

        A relay that restarts mid-pairing closed the dial and the phone gave up. Dial again once, with the same claim.

        """
        if name == "tag" {
            let commit = Data(text.utf8)
            let text = "object \(SigningProof.objectID("commit", commit))\ntype commit\ntag v2.1.0\ntagger \(who) 1765200000 +0100\n\nVersion 2.1.0\n"
            let request = SigningRequest(
                id: "demo", object: Data(text.utf8).base64EncodedString(), computer: "studio", folder: "/home/user/code/app",
                repository: "org/app", branch: "main", remainingMs: 522_000,
                proof: [.init(kind: "commit", data: commit.base64EncodedString())]
            )
            return show(demo: [PendingSignature(device: "demo", request: request)].compactMap(\.self))
        }
        let request = SigningRequest(
            id: "demo", object: Data(text.utf8).base64EncodedString(), computer: "studio", folder: "/home/user/code/app",
            repository: "org/app", branch: "fix/relay-retry", remainingMs: doubtful ? 72_000 : 522_000,
            proof: doubtful ? [] : [
                .init(kind: "tree", data: tree.base64EncodedString()), .init(kind: "tree", data: ""),
                .init(kind: "commit", data: parent.base64EncodedString()),
            ]
        )
        show(demo: [PendingSignature(device: "demo", request: request)].compactMap(\.self))
    }
}
#endif
