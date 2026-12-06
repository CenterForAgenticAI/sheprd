import Foundation
import Testing
@testable import SheprdRemoteCore

/// Which handles the phone keeps and hands out again. A computer revokes
/// the handles it holds when it drops this phone, so no two pairings may
/// share one: a revoked handle once reached every computer and the phone's
/// own self test, which all answered `gone` until the credential ran out.
@Suite struct PushRelayHandlesTests {
    static let studio = Fingerprint(String(repeating: "ab", count: 32))!
    static let laptop = Fingerprint(String(repeating: "cd", count: 32))!
    static let token = String(repeating: "0f", count: 32)
    static let later = Date(timeIntervalSince1970: 2_000_000_000)
    static let now = Date(timeIntervalSince1970: 1_900_000_000)

    static func key(_ holder: PushRelayHolder, kind: PushRelayKind = .alert, token: String = token) -> String {
        PushRelayHandles.key(kind: kind, token: token, credential: "credential", holder: holder)
    }

    static func made(_ handle: String, _ holder: PushRelayHolder, expires: Date = later) -> PushRelayHandles.Made {
        .init(key: key(holder), handle: handle, group: nil, holder: holder.name, expires: expires)
    }

    @Test func eachPairingAndThePhoneItselfGetTheirOwnHandle() {
        let keys: [String] = [
            Self.key(.pairing(fingerprint: Self.studio, device: "a")),
            Self.key(.pairing(fingerprint: Self.laptop, device: "a")),
            // Paired again with the same computer: the old record's
            // revocation must miss the new pairing's handles.
            Self.key(.pairing(fingerprint: Self.studio, device: "b")),
            Self.key(.thisPhone),
        ]
        #expect(Set(keys).count == keys.count)
        #expect(Self.key(.thisPhone) == Self.key(.thisPhone))
        #expect(Self.key(.thisPhone) == Self.key(.thisPhone, token: Self.token.uppercased()))
        #expect(Self.key(.thisPhone) != Self.key(.thisPhone, kind: .pushToStart))
    }

    @Test func aHandleTheRelayAnsweredGoneForIsNotHandedOutAgain() {
        var handles = PushRelayHandles()
        let evicted = handles.add(Self.made("self", .thisPhone), now: Self.now)
        #expect(evicted.isEmpty)
        #expect(handles.handle(forKey: Self.key(.thisPhone)) == "self")
        // Answered for revoking: `gone` may have been APNs's alone.
        let forgot = handles.forget(handle: "self", now: Self.now)
        #expect(forgot == ["self"])
        #expect(handles.handle(forKey: Self.key(.thisPhone)) == nil)
        let again = handles.forget(handle: "self", now: Self.now)
        #expect(again.isEmpty)
    }

    @Test func forgettingAPairingKeepsTheOthers() {
        let studio = PushRelayHolder.pairing(fingerprint: Self.studio, device: "a")
        let laptop = PushRelayHolder.pairing(fingerprint: Self.laptop, device: "a")
        var handles = PushRelayHandles()
        _ = handles.add(Self.made("studio", studio), now: Self.now)
        _ = handles.add(Self.made("laptop", laptop), now: Self.now)
        _ = handles.add(Self.made("old", studio, expires: Self.now.addingTimeInterval(1)), now: Self.now)
        // One whose credential ran out needs no revoking.
        let forgot = handles.forget(holder: studio, now: Self.now.addingTimeInterval(2))
        #expect(forgot == ["studio"])
        #expect(handles.handle(forKey: Self.key(studio)) == nil)
        #expect(handles.handle(forKey: Self.key(laptop)) == "laptop")
    }

    @Test func evictsTheOldestPastCapacityForRevokingAndDropsExpired() {
        var handles = PushRelayHandles()
        _ = handles.add(Self.made("expired", .thisPhone, expires: Self.now), now: Self.now)
        for index in 0 ..< PushRelayHandles.capacity {
            let evicted = handles.add(Self.made("h\(index)", .pairing(fingerprint: Self.studio, device: "\(index)")), now: Self.now)
            #expect(evicted.isEmpty)
        }
        #expect(!handles.made.contains { $0.handle == "expired" })
        let evicted = handles.add(Self.made("newest", .thisPhone), now: Self.now)
        #expect(evicted == ["h0"])
        #expect(handles.made.count == PushRelayHandles.capacity)
        #expect(handles.live(at: Self.now).last == "newest")
    }

    @Test func readsHandlesKeptBeforeTheyHadAHolder() throws {
        // The keychain item as earlier builds wrote it: an array of handles.
        let old = #"[{"key":"k","handle":"h","expires":0}]"#
        let handles = try JSONDecoder().decode(PushRelayHandles.self, from: Data(old.utf8))
        #expect(handles.made.map(\.handle) == ["h"])
        #expect(handles.made.first?.holder == nil)
        let again = try JSONDecoder().decode(PushRelayHandles.self, from: JSONEncoder().encode(handles))
        #expect(again == handles)
    }
}
