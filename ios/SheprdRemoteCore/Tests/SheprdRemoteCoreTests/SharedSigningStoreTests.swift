import Foundation
import Testing
@testable import SheprdRemoteCore

/// Computers that keep the latest choice and one key, as the daemons do.
private actor Computers: SharedSigningService {
    private var kept: [String: SharedSigning]
    private var down: Set<String> = []
    private var making: [String: SharedSigningFailure] = [:]
    /// Makes the key, and its answer is lost.
    private var mute: Set<String> = []
    private(set) var made: [String] = []
    private(set) var removed: [String: String] = [:]

    init(_ kept: [String: SharedSigning]) { self.kept = kept }

    func disconnect(_ device: String) { down.insert(device) }
    func connect(_ device: String) { down.remove(device) }
    func refuse(_ device: String, _ failure: SharedSigningFailure) { making[device] = failure }
    func silence(_ device: String) { mute.insert(device) }
    func set(_ mode: SigningMode, on device: String) { kept[device]?.mode = mode }
    func approval(_ device: String) -> SigningApproval? { kept[device]?.mode.approval }

    func shared(on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        guard !down.contains(device) else { throw .offline }
        guard let shared = kept[device] else { throw .unsupported }
        return shared
    }

    func choose(_ mode: SigningMode, on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        var shared = try await shared(on: device)
        shared.mode = shared.mode.latest(mode)
        if shared.mode.approval == .phone {
            shared.public = nil
            shared.holds = false
        }
        kept[device] = shared
        return shared
    }

    func make(on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        var shared = try await shared(on: device)
        if let failure = making[device] { throw failure }
        made.append(device)
        shared.public = line("key of \(device)")
        shared.holds = true
        kept[device] = shared
        if mute.contains(device) { throw .unknown("The request timed out.") }
        return shared
    }

    func remove(_ key: String, on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        var shared = try await shared(on: device)
        removed[device] = key
        if shared.public == key {
            shared.public = nil
            shared.holds = false
        }
        kept[device] = shared
        return shared
    }
}

@MainActor
private struct Phone {
    let computers: Computers
    let defaults: UserDefaults
    let store: SharedSigningStore

    init(_ kept: [String: SharedSigning]) {
        computers = Computers(kept)
        let name = "signing-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: name)!
        defaults.removePersistentDomain(forName: name)
        store = SharedSigningStore(computers, defaults: defaults, clock: { Date(timeIntervalSince1970: 1) })
    }

    /// The app started again.
    func again() -> SharedSigningStore {
        SharedSigningStore(computers, defaults: defaults, clock: { Date(timeIntervalSince1970: 2) })
    }
}

/// The public key line of a made-up key called `name`.
private func line(_ name: String) -> String {
    var bytes = Data(name.utf8)
    bytes.append(Data(count: 32 - bytes.count))
    let blob = Data([0, 0, 0, 11]) + Data("ssh-ed25519".utf8) + Data([0, 0, 0, 32]) + bytes
    return "ssh-ed25519 \(blob.base64EncodedString()) agents"
}

private let signs = SharedSigning(public: line("key"), holds: true)

@MainActor
@Test func aComputerThatWasAwayHearsTheChoiceOnceItIsBack() async {
    let phone = Phone(["mac": signs, "host": signs])
    await phone.computers.disconnect("host")
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.ask, devices: ["mac", "host"])
    #expect(await phone.computers.approval("mac") == .ask)
    #expect(phone.store.signsUnasked("host") && !phone.store.signsUnasked("mac"))

    await phone.computers.connect("host")
    let later = phone.again()
    #expect(later.approval == .ask)
    await later.follow(online: ["host"])
    #expect(await phone.computers.approval("host") == .ask)
    #expect(!later.signsUnasked("host"))
}

/// Whatever runs on a host can edit its record.
@MainActor
@Test func aHostCannotStopTheOthersFromAsking() async {
    let phone = Phone(["mac": signs, "host": signs])
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.ask, devices: ["mac", "host"])
    await phone.computers.set(SigningMode(.atOnce, updatedMs: .max), on: "host")
    await phone.store.load(["mac", "host"])
    #expect(await phone.computers.approval("mac") == .ask)
    // Nor does its made-up time hold against the person, or overflow.
    await phone.store.choose(.ask, devices: ["mac", "host"])
    await phone.store.choose(.atOnce, devices: ["mac", "host"])
    #expect(phone.store.approval == .atOnce)
    await phone.store.load(["mac", "host"])
    #expect(phone.store.approval == .atOnce)
    #expect(await phone.computers.approval("mac") == .atOnce)
}

@MainActor
@Test func aLaterChoiceOnAComputerBeatsTheOneOwedToIt() async {
    let phone = Phone(["mac": signs])
    await phone.store.load(["mac"])
    await phone.computers.disconnect("mac")
    await phone.store.choose(.ask, devices: ["mac"])
    await phone.computers.set(SigningMode(.atOnce, updatedMs: 1500), on: "mac")
    await phone.computers.connect("mac")
    let later = phone.again()
    await later.load(["mac"])
    #expect(later.approval == .atOnce)
    #expect(await phone.computers.approval("mac") == .atOnce)
}

@MainActor
@Test func aComputerThatWasAwayIsToldToRemoveTheKey() async {
    let phone = Phone(["mac": signs, "host": signs])
    await phone.computers.disconnect("host")
    await phone.store.load(["mac", "host"])
    await phone.store.remove(["mac", "host"])
    #expect(phone.store.awaitsRemoval("host") && !phone.store.awaitsRemoval("mac"))

    await phone.computers.connect("host")
    let later = phone.again()
    await later.follow(online: ["mac", "host"])
    #expect(await phone.computers.removed == ["mac": line("key"), "host": line("key")])
    #expect(!later.awaitsRemoval("host"))
}

@MainActor
@Test func theNextComputerMakesTheKeyOnlyAfterARefusal() async {
    let phone = Phone(["a": SharedSigning(), "b": SharedSigning()])
    await phone.computers.refuse("a", .refused("Sheprd is not open"))
    await phone.store.make(["a", "b"])
    #expect(await phone.computers.made == ["b"])
    #expect(phone.store.key == line("key of b") && phone.store.problem == nil)
}

@MainActor
@Test func anAnswerThatNeverCameMakesNoSecondKey() async {
    let phone = Phone(["a": SharedSigning(), "b": SharedSigning()])
    await phone.computers.silence("a")
    await phone.store.make(["a", "b"])
    #expect(await phone.computers.made == ["a"])
    #expect(phone.store.key == line("key of a") && phone.store.problem == nil)

    // It may be making one still, so nobody else is asked.
    let slow = Phone(["a": SharedSigning(), "b": SharedSigning()])
    await slow.computers.refuse("a", .unknown("The request timed out."))
    await slow.store.make(["a", "b"])
    #expect(await slow.computers.made.isEmpty)
    #expect(slow.store.problem == "The request timed out.")
}

@MainActor
@Test func computersThatDidNotAnswerAreNamed() async {
    let phone = Phone(["a": SharedSigning()])
    await phone.computers.disconnect("b")
    await phone.store.load(["a", "b", "old"])
    #expect(phone.store.settled && phone.store.silent == ["b"])
    #expect(phone.store.computers["old"] == .unsupported)
}

/// A made-up time does not carry over to what the person then chooses.
@MainActor
@Test func aChoiceMadeAfterAHostsMadeUpTimeLosesToALaterOne() async {
    let asks = SharedSigning(public: line("key"), holds: true, mode: SigningMode(.ask, updatedMs: 10))
    let phone = Phone(["mac": asks, "host": asks])
    await phone.store.load(["mac", "host"])
    await phone.computers.disconnect("mac")
    await phone.computers.set(SigningMode(.ask, updatedMs: .max), on: "host")
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.atOnce, devices: ["mac", "host"])
    // Then, at the Mac, the person has commits wait after all.
    await phone.computers.set(SigningMode(.ask, updatedMs: 1500), on: "mac")
    await phone.computers.connect("mac")
    let later = phone.again()
    await later.follow(online: ["mac"])
    #expect(await phone.computers.approval("mac") == .ask)
    #expect(later.approval == .ask)
}

@MainActor
@Test func ofDifferentKeysThePersonPicksTheirs() async {
    let phone = Phone(["mac": SharedSigning(public: line("mine"), holds: true), "a": SharedSigning(public: line("a"), holds: true), "b": SharedSigning(public: line("a"), holds: true)])
    await phone.store.load(["mac", "a", "b"])
    #expect(phone.store.key == nil)
    #expect(phone.store.keys == [line("mine"): ["mac"], line("a"): ["a", "b"]])
    // None is made beside them, and none removed by guess.
    await phone.store.make(["mac", "a", "b"])
    await phone.store.remove(["mac", "a", "b"])
    #expect(await phone.computers.made.isEmpty)
    #expect(await phone.computers.removed.isEmpty)

    phone.store.pick(line("mine"))
    let later = phone.again()
    await later.load(["mac", "a", "b"])
    #expect(later.key == line("mine"))
}

/// The phone goes on asking, and tells the host each time.
@MainActor
@Test func aChoiceToAskStandsOverAHostsMadeUpTime() async {
    let mode = SigningMode(.atOnce, updatedMs: .max - 1)
    let phone = Phone(["mac": signs, "host": SharedSigning(public: line("key"), holds: true, mode: mode)])
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.ask, devices: ["mac", "host"])
    #expect(await phone.computers.approval("host") == .ask)
    await phone.computers.set(SigningMode(.atOnce, updatedMs: .max), on: "host")
    let later = phone.again()
    await later.load(["mac", "host"])
    #expect(later.approval == .ask)
    #expect(await phone.computers.approval("host") == .ask)
    #expect(await phone.computers.approval("mac") == .ask)
}

/// With the computer that has it away, a host's own key is not taken for it.
@MainActor
@Test func aPickedKeyIsNotReplacedByTheOnlyOneNamed() async {
    let phone = Phone(["mac": SharedSigning(public: line("mine"), holds: true), "host": signs])
    await phone.store.load(["mac", "host"])
    phone.store.pick(line("mine"))
    await phone.computers.disconnect("mac")
    await phone.store.load(["mac", "host"])
    #expect(phone.store.key == nil && phone.store.disputed)
    #expect(phone.store.missing == line("mine"))
}

@MainActor
@Test func aKeyThatIsMoreThanOneKeyIsNotShown() async {
    let two = line("key") + "\n" + line("theirs")
    let phone = Phone(["host": SharedSigning(public: two, holds: true)])
    await phone.store.load(["host"])
    #expect(phone.store.keys.isEmpty && phone.store.silent == ["host"])
    #expect(SharedSigning.isKey(line("key")))
    for bad in [two, line("key") + "\t", "ssh-rsa AAAA a", "ssh-ed25519 AAAA a", "ssh-ed25519  AAAA"] {
        #expect(!SharedSigning.isKey(bad))
    }
}

/// Each computer drops its key as it hears, one that was away later.
@MainActor
@Test func signingOnThePhoneTakesTheKeyFromEveryComputer() async {
    let phone = Phone(["mac": signs, "host": signs])
    await phone.computers.disconnect("host")
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.phone, devices: ["mac", "host"])
    #expect(phone.store.approval == .phone && phone.store.keys.isEmpty)
    #expect(phone.store.signsUnasked("host") && !phone.store.signsUnasked("mac"))

    await phone.computers.connect("host")
    let later = phone.again()
    await later.follow(online: ["host"])
    #expect(await phone.computers.approval("host") == .phone)
    #expect(!later.signsUnasked("host"))

    // Not even a made-up time ends it on a host.
    for loose in [SigningApproval.ask, .atOnce] {
        await phone.computers.set(SigningMode(loose, updatedMs: .max - 1), on: "host")
        await later.load(["mac", "host"])
        #expect(await phone.computers.approval("host") == .phone)
        #expect(later.approval == .phone)
    }
    // Back to a key they share: a new one, which nothing here disputes.
    await later.choose(.atOnce, devices: ["mac"])
    await later.make(["mac"])
    #expect(later.key == line("key of mac") && !later.disputed)
}

/// Set up on a computer or another phone: shown here, and passed on to no
/// computer, which would lose its key by a host's word.
@MainActor
@Test func signingOnThePhoneChosenElsewhereIsOnlyShown() async {
    let phone = Phone(["mac": signs, "host": signs])
    await phone.store.load(["mac", "host"])
    await phone.computers.set(SigningMode(.phone, updatedMs: 900), on: "host")
    await phone.store.load(["mac", "host"])
    #expect(phone.store.approval == .phone && phone.store.signsUnasked("mac"))
    #expect(await phone.computers.approval("mac") == .atOnce)

    // The person has the last word, both ways.
    await phone.store.choose(.atOnce, devices: ["mac", "host"])
    #expect(phone.store.approval == .atOnce)
    #expect(await phone.computers.approval("host") == .atOnce)
    await phone.computers.set(SigningMode(.phone, updatedMs: 5000), on: "host")
    await phone.store.load(["mac", "host"])
    await phone.store.choose(.phone, devices: ["mac", "host"])
    #expect(await phone.computers.approval("mac") == .phone)
}
