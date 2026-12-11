import CryptoKit
import Foundation
@testable import SheprdRemoteCore
import Testing

/// A commit the daemon's tests wrote: read, checked, and signed here to the
/// same bytes.
struct SigningTests {
    struct Example: Decodable {
        var response: SigningRequests
        var files: [String]
        var signedData: Data
        var publicKey: String
        var decisions: [SigningDecision]

        enum CodingKeys: String, CodingKey {
            case response, files, decisions
            case signedData = "signed_data"
            case publicKey = "public_key"
        }
    }

    let example: Example
    let request: SigningRequest
    let object: SigningObject

    init() throws {
        let url = try #require(Bundle.module.url(forResource: "v1", withExtension: "json", subdirectory: "Fixtures/signing"))
        example = try JSONDecoder().decode(Example.self, from: Data(contentsOf: url))
        request = try #require(example.response.requests.first)
        object = try #require(Data(base64Encoded: request.object).flatMap(SigningObject.init))
    }

    @Test func readsTheCommit() {
        #expect(object.subject == "fix: two")
        #expect(object.body == "Why it changed.")
        #expect(object.committer == .init(name: "A Person", email: "a@example.com"))
        #expect(request.remainingMs == 522_000)
    }

    @Test func signsTheSameBytes() throws {
        let point = try #require(example.response.key.flatMap(Base64URL.decode))
        let key = try P256.Signing.PublicKey(x963Representation: point)
        #expect(SSHSignature.publicKey(key) == example.publicKey)
        #expect(SSHSignature.signedData(for: object.bytes) == example.signedData)
        guard case let .sign(raw) = example.decisions[1] else { Issue.record("no signature"); return }
        #expect(key.isValidSignature(try .init(rawRepresentation: raw), for: example.signedData))
        #expect(example.decisions[0] == .deny)
        let sent = try JSONEncoder().encode(example.decisions[1])
        #expect(try JSONDecoder().decode(SigningDecision.self, from: sent) == example.decisions[1])
    }

    @Test func listsTheFilesItCanProve() {
        let changes = SigningProof.changes(of: object, proof: request.proof)
        #expect(changes?.map { "\($0.mark.rawValue) \($0.path)" } == example.files)
    }

    /// A computer that leaves an object out, or sends another in its place,
    /// gets no list rather than a shorter one.
    @Test func anythingMissingIsNoListAtAll() throws {
        for index in request.proof.indices {
            var proof = request.proof
            let removed = proof.remove(at: index)
            #expect(SigningProof.changes(of: object, proof: proof) == nil)
            var data = try #require(Data(base64Encoded: removed.data))
            data[data.startIndex + 1] ^= 1
            proof.append(.init(kind: removed.kind, data: data.base64EncodedString()))
            #expect(SigningProof.changes(of: object, proof: proof) == nil)
        }
    }

    @Test func refusesWhatIsNotACommitOrTag() {
        let text = String(decoding: object.bytes, as: UTF8.self)
        let bad = [
            "", "hello", "certificate version 0.1\npusher A <a@b> 1 +0000\n\nx\n",
            text.replacingOccurrences(of: "author", with: "writer"),
            text.replacingOccurrences(of: "\n\n", with: "\ngpgsig x\n\n"),
            text.replacingOccurrences(of: "\n\n", with: "\ntree x\n\n"),
            text.replacingOccurrences(of: "\n\nfix", with: "\n\n\0fix"),
        ]
        for text in bad { #expect(SigningObject(Data(text.utf8)) == nil, "\(text)") }
        let tag = "object \(String(repeating: "a", count: 40))\ntype commit\ntag v1\ntagger A <a@b> 1 +0000\n\nOne\n"
        #expect(SigningObject(Data(tag.utf8))?.kind == .tag(name: "v1"))
    }

    @Test func showsWhatWouldHideText() {
        #expect(SigningObject.visible("safe\u{202E}evil\u{1B}[2K") == "safe\\u{202e}evil\\u{1b}[2K")
        #expect(SigningObject.visible("a\nb", lines: true) == "a\nb")
        #expect(SigningObject.visible("👩‍💻 é") == "👩‍💻 é")
    }
}
