import CryptoKit
import Foundation
import Testing
@testable import SheprdRemoteCore

/// The vault's shared format (`Fixtures/vault/v1.json`), which Android
/// checks against the same vectors.
struct VaultTests {
    struct Fixture: Decodable {
        struct Seal: Decodable {
            let id: String
            let name: String
            let value: String
            let nonce: String
            let sealed: String
        }

        struct Failing: Decodable {
            let why: String
            let id: String
            let name: String
            let sealed: String
        }

        struct Names: Decodable {
            let valid: [String]
            let invalid: [String]
        }

        struct Values: Decodable {
            let max_bytes: Int
            let invalid: [String]
        }

        let key: String
        let seal: [Seal]
        let must_fail: [Failing]
        let names: Names
        let values: Values
    }

    static func fixture() throws -> Fixture {
        let url = try #require(Bundle.module.url(forResource: "Fixtures/vault/v1", withExtension: "json"))
        return try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
    }

    static func key(_ fixture: Fixture) throws -> SymmetricKey {
        SymmetricKey(data: try #require(Data(base64Encoded: fixture.key)))
    }

    @Test func opensEverySealVector() throws {
        let fixture = try Self.fixture()
        let key = try Self.key(fixture)
        for vector in fixture.seal {
            let opened = try VaultSeal.open(vector.sealed, id: vector.id, name: vector.name, key: key)
            #expect(opened.text == vector.value)
        }
    }

    @Test func sealsEveryVectorWithItsNonce() throws {
        let fixture = try Self.fixture()
        let key = try Self.key(fixture)
        for vector in fixture.seal {
            let nonce = try AES.GCM.Nonce(data: #require(Data(base64Encoded: vector.nonce)))
            let sealed = try VaultSeal.seal(VaultSecret(vector.value), id: vector.id, name: vector.name, key: key, nonce: nonce)
            #expect(sealed == vector.sealed)
        }
    }

    @Test func refusesEveryMustFailVector() throws {
        let fixture = try Self.fixture()
        let key = try Self.key(fixture)
        #expect(!fixture.must_fail.isEmpty)
        for vector in fixture.must_fail {
            #expect(throws: VaultError.open, "\(vector.why)") {
                try VaultSeal.open(vector.sealed, id: vector.id, name: vector.name, key: key)
            }
        }
    }

    @Test func refusesAnotherKey() throws {
        let vector = try #require(try Self.fixture().seal.first)
        #expect(throws: VaultError.open) {
            try VaultSeal.open(vector.sealed, id: vector.id, name: vector.name, key: SymmetricKey(size: .bits256))
        }
    }

    @Test func checksNames() throws {
        let fixture = try Self.fixture()
        for name in fixture.names.valid { #expect(VaultRules.isValidName(name), "\(name)") }
        for name in fixture.names.invalid { #expect(!VaultRules.isValidName(name), "\(name)") }
    }

    @Test func checksValues() throws {
        let fixture = try Self.fixture()
        #expect(fixture.values.max_bytes == VaultRules.valueMaxBytes)
        for value in fixture.values.invalid {
            #expect(throws: VaultError.valueBlank) { try VaultRules.checkValue(VaultSecret(value)) }
        }
        try VaultRules.checkValue(VaultSecret(String(repeating: "x", count: VaultRules.valueMaxBytes)))
        #expect(throws: VaultError.valueTooLarge) {
            try VaultRules.checkValue(VaultSecret(String(repeating: "x", count: VaultRules.valueMaxBytes + 1)))
        }
        // Bytes, not characters: 32,768 two-byte characters fill the limit.
        try VaultRules.checkValue(VaultSecret(String(repeating: "é", count: VaultRules.valueMaxBytes / 2)))
        #expect(throws: VaultError.valueTooLarge) {
            try VaultRules.checkValue(VaultSecret(String(repeating: "é", count: VaultRules.valueMaxBytes / 2 + 1)))
        }
    }

    @Test func checksLabelAndNote() {
        #expect(throws: VaultError.labelTooLong) {
            try VaultDraft(name: "A", label: String(repeating: "l", count: 201)).check()
        }
        #expect(throws: VaultError.noteTooLong) {
            try VaultDraft(name: "A", note: String(repeating: "n", count: 4_097)).check()
        }
        #expect(throws: Never.self) {
            try VaultDraft(name: "A", label: String(repeating: "l", count: 200), note: String(repeating: "n", count: 4_096)).check()
        }
    }

    @Test func roundTripsAFreshSeal() throws {
        let key = SymmetricKey(size: .bits256)
        let value = VaultSecret("fresh value ✓\n")
        let first = try VaultSeal.seal(value, id: "id", name: "NAME", key: key)
        let second = try VaultSeal.seal(value, id: "id", name: "NAME", key: key)
        #expect(first != second, "every seal takes a new nonce")
        #expect(try VaultSeal.open(first, id: "id", name: "NAME", key: key) == value)
        #expect(Data(base64Encoded: first)?.count == 12 + value.text.utf8.count + 16)
    }

    @Test func renamingSealsAgain() throws {
        let key = SymmetricKey(size: .bits256)
        var vault = VaultFile()
        let entry = try vault.add(VaultDraft(name: "OLD"), value: VaultSecret("v"), key: key, now: 10)
        let renamed = try vault.update(entry.id, to: VaultDraft(name: "NEW"), key: key, now: 20)
        #expect(renamed.sealed != entry.sealed)
        #expect(renamed.id == entry.id && renamed.created == 10 && renamed.updated == 20)
        #expect(try vault.value(entry.id, key: key).text == "v")
        #expect(throws: VaultError.open) { try VaultSeal.open(renamed.sealed, id: entry.id, name: "OLD", key: key) }
        // A rename cannot happen without the key that re-seals it.
        #expect(throws: VaultError.open) { try vault.update(entry.id, to: VaultDraft(name: "OTHER"), key: nil) }
        #expect(vault.entry(entry.id)?.name == "NEW")
    }

    @Test func editsMetadataWithoutTheKey() throws {
        let key = SymmetricKey(size: .bits256)
        var vault = VaultFile()
        let entry = try vault.add(VaultDraft(name: "TOKEN"), value: VaultSecret("v"), key: key)
        #expect(!vault.needsKey(entry.id, draft: VaultDraft(name: "TOKEN", label: "x"), newValue: false))
        #expect(vault.needsKey(entry.id, draft: VaultDraft(name: "RENAMED"), newValue: false))
        #expect(vault.needsKey(nil, draft: VaultDraft(name: "TOKEN"), newValue: true))
        let scope = VaultScope(anyComputer: true, computers: [" dev ", "dev", ""], repositories: ["https://github.com/o/r"])
        let edited = try vault.update(entry.id, to: VaultDraft(name: "TOKEN", label: " Prod ", scope: scope), key: nil)
        #expect(edited.sealed == entry.sealed)
        #expect(edited.label == "Prod")
        #expect(edited.scope.computers == ["dev"])
        #expect(edited.defaultDestination == "env", "a default destination follows the scope")
    }

    @Test func refusesDuplicateNames() throws {
        let key = SymmetricKey(size: .bits256)
        var vault = VaultFile()
        try vault.add(VaultDraft(name: "A"), value: VaultSecret("1"), key: key)
        let b = try vault.add(VaultDraft(name: "B"), value: VaultSecret("2"), key: key)
        #expect(throws: VaultError.nameTaken) { try vault.add(VaultDraft(name: "A"), value: VaultSecret("3"), key: key) }
        #expect(throws: VaultError.nameTaken) { try vault.update(b.id, to: VaultDraft(name: "A"), key: key) }
        // Names are case-sensitive, as environment keys are.
        try vault.add(VaultDraft(name: "a"), value: VaultSecret("4"), key: key)
        #expect(vault.entries.map(\.name) == ["A", "B", "a"])
    }

    @Test func capsTheVaultAtAThousandEntries() throws {
        let key = SymmetricKey(size: .bits256)
        let sealed = try VaultSeal.seal(VaultSecret("v"), id: "x", name: "X", key: key)
        var vault = VaultFile(entries: (0..<VaultRules.maxEntries).map {
            VaultEntry(id: "id\($0)", name: "K\($0)", created: 0, updated: 0, sealed: sealed)
        })
        #expect(throws: VaultError.full) { try vault.add(VaultDraft(name: "ONE_MORE"), value: VaultSecret("v"), key: key) }
        try vault.remove("id0")
        try vault.add(VaultDraft(name: "ONE_MORE"), value: VaultSecret("v"), key: key)
        #expect(vault.entries.count == VaultRules.maxEntries)
    }

    @Test func refusedAddsLeaveTheVaultAlone() throws {
        let key = SymmetricKey(size: .bits256)
        var vault = VaultFile()
        #expect(throws: VaultError.nameInvalid) { try vault.add(VaultDraft(name: "9A"), value: VaultSecret("v"), key: key) }
        #expect(throws: VaultError.valueBlank) { try vault.add(VaultDraft(name: "A"), value: VaultSecret(" \n"), key: key) }
        #expect(vault.entries.isEmpty)
    }

    @Test func encodesRecordsInSnakeCase() throws {
        let entry = VaultEntry(
            id: "0f8b1c2a-1111-4c2e-9b1a-000000000001", name: "A", label: "l", note: "n",
            scope: VaultScope(anyComputer: false, computers: ["dev"], repositories: ["https://github.com/o/r"]),
            created: 1, updated: 2, sealed: "AAAA"
        )
        let json = try VaultFile(entries: [entry]).json()
        let object = try #require(try JSONSerialization.jsonObject(with: json) as? [String: Any])
        #expect(object["version"] as? Int == 1)
        let record = try #require((object["entries"] as? [[String: Any]])?.first)
        #expect(Set(record.keys) == ["id", "name", "label", "note", "scope", "default_destination", "created", "updated", "sealed"])
        #expect(record["default_destination"] as? String == "env-file:.env.local")
        let scope = try #require(record["scope"] as? [String: Any])
        #expect(Set(scope.keys) == ["any_computer", "computers", "repositories"])
        #expect(try VaultFile(json: json) == VaultFile(entries: [entry]))
    }

    @Test func refusesAnotherFileVersion() {
        #expect(throws: VaultError.format) { try VaultFile(json: Data(#"{"version":2,"entries":[]}"#.utf8)) }
    }

    @Test func sealsTheFileUnderTheMetadataKey() throws {
        let key = SymmetricKey(size: .bits256)
        let file = VaultFile(entries: [VaultEntry(id: "i", name: "SECRET_NAME", created: 0, updated: 0, sealed: "AAAA")])
        let sealed = try file.sealed(metadataKey: key)
        #expect(sealed.range(of: Data("SECRET_NAME".utf8)) == nil)
        #expect(try VaultFile(sealed: sealed, metadataKey: key) == file)
        #expect(throws: VaultError.open) { try VaultFile(sealed: sealed, metadataKey: SymmetricKey(size: .bits256)) }
    }

    @Test func redactsSecrets() {
        let secret = VaultSecret("hunter2")
        #expect(!"\(secret)".contains("hunter2"))
        #expect(!String(reflecting: secret).contains("hunter2"))
        #expect(!String(describing: [secret]).contains("hunter2"))
        var dumped = ""
        dump(secret, to: &dumped)
        #expect(!dumped.contains("hunter2"))
    }
}
