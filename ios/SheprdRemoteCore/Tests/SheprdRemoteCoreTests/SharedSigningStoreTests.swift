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
        kept[device] = shared
        return shared
    }

    func make(on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        var shared = try await shared(on: device)
        if let failure = making[device] { throw failure }
        made.append(device)
        shared.public = "key of \(device)"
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

private let signs = SharedSigning(public: "key", holds: true)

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
    #expect(await phone.computers.removed == ["mac": "key", "host": "key"])
    #expect(!later.awaitsRemoval("host"))
}

@MainActor
@Test func theNextComputerMakesTheKeyOnlyAfterARefusal() async {
    let phone = Phone(["a": SharedSigning(), "b": SharedSigning()])
    await phone.computers.refuse("a", .refused("Sheprd is not open"))
    await phone.store.make(["a", "b"])
    #expect(await phone.computers.made == ["b"])
    #expect(phone.store.key == "key of b" && phone.store.problem == nil)
}

@MainActor
@Test func anAnswerThatNeverCameMakesNoSecondKey() async {
    let phone = Phone(["a": SharedSigning(), "b": SharedSigning()])
    await phone.computers.silence("a")
    await phone.store.make(["a", "b"])
    #expect(await phone.computers.made == ["a"])
    #expect(phone.store.key == "key of a" && phone.store.problem == nil)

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
    let asks = SharedSigning(public: "key", holds: true, mode: SigningMode(.ask, updatedMs: 10))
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
    let phone = Phone(["mac": SharedSigning(public: "mine", holds: true), "a": SharedSigning(public: "a", holds: true), "b": SharedSigning(public: "a", holds: true)])
    await phone.store.load(["mac", "a", "b"])
    #expect(phone.store.key == nil)
    #expect(phone.store.keys == ["mine": ["mac"], "a": ["a", "b"]])
    // None is made beside them, and none removed by guess.
    await phone.store.make(["mac", "a", "b"])
    await phone.store.remove(["mac", "a", "b"])
    #expect(await phone.computers.made.isEmpty)
    #expect(await phone.computers.removed.isEmpty)

    phone.store.pick("mine")
    let later = phone.again()
    await later.load(["mac", "a", "b"])
    #expect(later.key == "mine")
}
