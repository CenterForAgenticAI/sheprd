import Foundation
import Observation

/// Asks computers about the key they all sign with. The app does so over the
/// network; tests keep computers of their own.
public protocol SharedSigningService: Sendable {
    func shared(on device: String) async throws(SharedSigningFailure) -> SharedSigning
    func choose(_ mode: SigningMode, on device: String) async throws(SharedSigningFailure) -> SharedSigning
    /// Has the app open there make the key, and pass it on to the others.
    func make(on device: String) async throws(SharedSigningFailure) -> SharedSigning
    /// Has that computer, and all its app reaches, forget `key`.
    func remove(_ key: String, on device: String) async throws(SharedSigningFailure) -> SharedSigning
}

public enum SharedSigningFailure: Error, Equatable {
    /// Not connected, so nothing was asked.
    case offline
    /// Its Sheprd is too old to share a key with phones.
    case unsupported
    case cancelled
    /// It answered that it did not do it, and why.
    case refused(String)
    /// It may have done it: no answer came, or none that says.
    case unknown(String)
}

/// The one key agents sign commits with, on every computer, and whether each
/// commit waits for the person, or for their phone to sign it (`docs/remote-signing-plan.md`). The computers
/// keep the key; this device only shows it and tells them what was chosen.
@MainActor
@Observable
public final class SharedSigningStore {
    public enum Computer: Equatable, Sendable {
        case asking, offline, unsupported
        case failed(String)
        case known(SharedSigning)
    }

    public enum Work: Equatable, Sendable { case making, removing }

    /// What this device remembers across launches.
    private struct Saved: Codable, Equatable {
        var choice = SigningChoice()
        /// The key each computer still has to be told to remove.
        var removals: [String: String] = [:]
        /// The key the person made, copied or picked on this device.
        var picked: String?
    }

    public private(set) var computers: [String: Computer] = [:]
    public private(set) var work: Work?
    public private(set) var problem: String?
    private var saved: Saved {
        didSet {
            guard saved != oldValue else { return }
            defaults.set(try? JSONEncoder().encode(saved), forKey: Self.savedKey)
        }
    }

    @ObservationIgnored private let service: any SharedSigningService
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let clock: @MainActor () -> Date
    private static let savedKey = "signing.shared"

    public init(
        _ service: any SharedSigningService, defaults: UserDefaults = .standard,
        clock: @escaping @MainActor () -> Date = { .now }
    ) {
        self.service = service
        self.defaults = defaults
        self.clock = clock
        let data = defaults.data(forKey: Self.savedKey)
        saved = data.flatMap { try? JSONDecoder().decode(Saved.self, from: $0) } ?? Saved()
    }

    // MARK: What is known

    /// How commits are signed: as chosen here, or on a computer or another
    /// phone that has a phone sign since.
    public var approval: SigningApproval { elsewhere ? .phone : saved.choice.mode.approval }

    /// The choice that the phone signs was not made here, though a computer
    /// follows a later one.
    private var elsewhere: Bool {
        let mine = saved.choice.mode
        return mine.approval != .phone && computers.values.contains { state in
            guard let theirs = state.shared?.mode else { return false }
            return theirs.approval == .phone && theirs.latest(mine) == theirs
        }
    }

    /// The devices that sign, each with the computers it signs for.
    public var signers: [SigningDevice: [String]] {
        let all = computers.flatMap { device, state in (state.shared?.signers ?? []).map { (signer: $0, device: device) } }
        return Dictionary(grouping: all, by: \.signer).mapValues { $0.map(\.device).sorted() }
    }

    /// The keys computers name, each with those that name it. More than one
    /// is for the person to settle: any host can name a key of its own, and
    /// GitHub would then show whatever it signs as theirs.
    public var keys: [String: [String]] {
        let named = computers.compactMap { device, state in state.shared?.public.map { (key: $0, device: device) } }
        return Dictionary(grouping: named, by: \.key).mapValues { $0.map(\.device).sorted() }
    }

    /// The one the person picked, while a computer names it; before any was
    /// picked, the one all computers name.
    public var key: String? {
        let keys = keys
        if let picked = saved.picked { return keys[picked] == nil ? nil : picked }
        return keys.count == 1 ? keys.keys.first : nil
    }

    /// The person has to say which key is theirs: computers name several, or
    /// only one they did not pick.
    public var disputed: Bool { keys.count > 1 || (key == nil && !keys.isEmpty) }

    /// The key picked here before, which no computer that answered names.
    public var missing: String? { key == nil ? saved.picked : nil }

    /// The person takes `key` for theirs.
    public func pick(_ key: String) { saved.picked = key }

    /// Every computer was asked, so no key means none that answered has one.
    public var settled: Bool { !computers.isEmpty && !computers.values.contains(.asking) }

    /// Computers that did not answer, and so may have a key.
    public var silent: [String] {
        computers.filter { _, state in
            switch state {
            case .offline, .failed: true
            case .asking, .unsupported, .known: false
            }
        }.map(\.key).sorted()
    }

    /// Whether `device` still has to hear that the key is to be removed.
    public func awaitsRemoval(_ device: String) -> Bool { saved.removals[device] != nil }

    /// Whether `device` has the key and signs without the person, who chose
    /// otherwise: it was not told yet, or its record says so.
    public func signsUnasked(_ device: String) -> Bool {
        guard approval > .atOnce else { return false }
        if let shared = computers[device]?.shared { return shared.public != nil && shared.mode.approval < approval }
        return saved.choice.owed[device] != nil
    }

    // MARK: Following computers

    /// Reads every paired computer, and tells each what it missed.
    public func load(_ devices: [String]) async {
        let paired = Set(devices)
        computers = computers.filter { paired.contains($0.key) }
        saved.choice.keep(paired)
        saved.removals = saved.removals.filter { paired.contains($0.key) }
        for device in devices where computers[device] == nil { computers[device] = .asking }
        await each(devices) { await self.catchUp($0) }
    }

    /// Tells the computers just reached what they missed. Asks nothing of
    /// those that missed nothing.
    public func follow(online devices: [String]) async {
        await each(devices.filter { saved.removals[$0] != nil || saved.choice.owed[$0] != nil }) {
            await self.catchUp($0)
        }
    }

    private func catchUp(_ device: String) async {
        if let key = saved.removals[device], await !remove(key, on: device) { return }
        guard let shared = await ask(device, { service throws(SharedSigningFailure) in try await service.shared(on: device) }) else { return }
        await tell(device, after: shared)
    }

    /// Passes the choice on to `device`, which said `shared`, if it needs it.
    private func tell(_ device: String, after shared: SharedSigning) async {
        guard let mode = saved.choice.hear(shared.mode, from: device, now: now) else { return }
        let answer = await ask(device) { service throws(SharedSigningFailure) in try await service.choose(mode, on: device) }
        guard let answer else { return }
        saved.choice.heard(mode, by: device)
        if saved.choice.owed[device] == nil { _ = saved.choice.hear(answer.mode, from: device, now: now) }
    }

    /// Asks `device`, and keeps what it said, or why it did not.
    @discardableResult
    private func ask(
        _ device: String, _ call: (any SharedSigningService) async throws(SharedSigningFailure) -> SharedSigning
    ) async -> SharedSigning? {
        do {
            let shared = try checked(await call(service))
            computers[device] = .known(shared)
            return shared
        } catch {
            if let state = Computer(error) { computers[device] = state }
            return nil
        }
    }

    /// What a computer says is a key has to be one.
    private func checked(_ shared: SharedSigning) throws(SharedSigningFailure) -> SharedSigning {
        if let key = shared.public, !SharedSigning.isKey(key) {
            throw .unknown(String(localized: "Its key could not be read"))
        }
        return shared
    }

    // MARK: Choosing

    public func choose(_ approval: SigningApproval, devices: [String]) async {
        guard approval != saved.choice.mode.approval || elsewhere else { return }
        problem = nil
        // It goes from every computer, so none is the person's any more.
        if approval == .phone { saved.picked = nil }
        let heard = computers.values.compactMap(\.shared?.mode)
        saved.choice.choose(approval, now: now, devices: devices, heard: heard)
        await each(devices) { device in
            guard let shared = self.computers[device]?.shared else { return await self.catchUp(device) }
            await self.tell(device, after: shared)
        }
    }

    // MARK: The key

    /// Asks the computers in turn: the first whose app is open makes it, and
    /// passes it on to the others. Goes on to the next only once one said it
    /// made none, so there are never two.
    public func make(_ devices: [String]) async {
        guard work == nil else { return }
        work = .making
        problem = nil
        defer { work = nil }
        // One may have been made since this page was opened.
        await load(devices)
        guard keys.isEmpty else { return }
        problem = await making(devices.filter { computers[$0]?.shared != nil })
        await load(devices)
        if !keys.isEmpty { problem = nil }
    }

    /// Why there is no key; `nil` once one was made.
    private func making(_ devices: [String]) async -> String? {
        var failure = String(localized: "Open Sheprd on one of your computers, then try again.")
        for device in devices {
            do {
                let shared = try checked(await service.make(on: device))
                computers[device] = .known(shared)
                saved.picked = shared.public
                return nil
            } catch {
                switch error {
                case .offline, .unsupported:
                    computers[device] = Computer(error)
                case .cancelled:
                    return failure
                case let .refused(message):
                    failure = message
                    guard let shared = await reread(device) else { return failure }
                    if shared.public != nil { return nil }
                case let .unknown(message):
                    // Its app may be making one still.
                    return await reread(device)?.public == nil ? message : nil
                }
            }
        }
        return failure
    }

    private func reread(_ device: String) async -> SharedSigning? {
        await ask(device) { service throws(SharedSigningFailure) in try await service.shared(on: device) }
    }

    /// Has every computer forget the key. One that does not answer is told
    /// once it is back, also after this app was closed.
    public func remove(_ devices: [String]) async {
        guard work == nil, let key else { return }
        work = .removing
        problem = nil
        saved.picked = nil
        defer { work = nil }
        for device in devices where computers[device] != .unsupported { saved.removals[device] = key }
        await each(devices.filter(awaitsRemoval)) { _ = await self.remove(key, on: $0) }
    }

    /// Whether `device` answered, and so is done.
    private func remove(_ key: String, on device: String) async -> Bool {
        do {
            let shared = try checked(await service.remove(key, on: device))
            computers[device] = .known(shared)
        } catch {
            if let state = Computer(error) { computers[device] = state }
            switch error {
            case .unsupported: break
            case .offline, .cancelled: return false
            case let .refused(message), let .unknown(message):
                problem = message
                return false
            }
        }
        if saved.removals[device] == key { saved.removals[device] = nil }
        return true
    }

    private var now: UInt64 { UInt64(max(0, clock().timeIntervalSince1970 * 1000)) }

    private func each(_ devices: [String], _ act: @escaping @MainActor @Sendable (String) async -> Void) async {
        await withTaskGroup(of: Void.self) { group in
            for device in devices { group.addTask { await act(device) } }
        }
    }

    #if DEBUG
    /// Computers to draw without one (`-signingDemo key`).
    public func show(demo: [String: Computer], _ approval: SigningApproval) {
        computers = demo
        saved = Saved()
        saved.choice.choose(approval, now: 1, devices: [], heard: [])
    }
    #endif
}

extension SharedSigningStore.Computer {
    public var shared: SharedSigning? {
        if case let .known(shared) = self { shared } else { nil }
    }

    /// What a computer that failed this way shows; `nil` changes nothing.
    init?(_ failure: SharedSigningFailure) {
        switch failure {
        case .offline: self = .offline
        case .unsupported: self = .unsupported
        case .cancelled: return nil
        case let .refused(message), let .unknown(message): self = .failed(message)
        }
    }
}
