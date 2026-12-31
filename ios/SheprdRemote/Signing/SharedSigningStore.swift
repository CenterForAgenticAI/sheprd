import Foundation
import SheprdRemoteCore

/// The one key agents sign commits with, on every computer, and whether each
/// commit waits for the person (`docs/remote-signing-plan.md`). The computers
/// keep the key; this device only shows it and tells them what was chosen.
@MainActor
@Observable
final class SharedSigningStore {
    enum Computer: Equatable {
        case asking, offline, unsupported
        case known(SharedSigning)
    }

    enum Work: Equatable { case making, removing }

    private(set) var computers: [String: Computer] = [:]
    private(set) var work: Work?
    private(set) var problem: String?
    /// The latest choice known: made here, or heard from a computer. Kept, so
    /// one that was away hears it when this page is next open.
    private(set) var mode = SharedSigningStore.saved() {
        didSet { UserDefaults.standard.set(try? JSONEncoder().encode(mode), forKey: Self.modeKey) }
    }

    private static let modeKey = "signing.mode"

    private static func saved() -> SigningMode {
        let data = UserDefaults.standard.data(forKey: modeKey)
        return data.flatMap { try? JSONDecoder().decode(SigningMode.self, from: $0) } ?? SigningMode()
    }

    /// The key most computers name.
    var key: String? {
        let named = computers.values.compactMap { if case let .known(shared) = $0 { shared.public } else { nil } }
        return Dictionary(grouping: named, by: \.self).max { ($0.value.count, $1.key) < ($1.value.count, $0.key) }?.key
    }

    /// Every computer was asked, so no key means there is none.
    var settled: Bool { !computers.isEmpty && !computers.values.contains(.asking) }

    func load(_ fleet: Fleet, devices: [String]) async {
        #if DEBUG
        if Self.demo != nil { return showDemo(devices) }
        #endif
        computers = computers.filter { devices.contains($0.key) }
        for device in devices where computers[device] == nil { computers[device] = .asking }
        await each(devices, fleet) { client, token in try await client.sharedSigning(bearer: token) }
        await tell(fleet)
    }

    func choose(confirm: Bool, fleet: Fleet) {
        guard confirm != mode.confirm else { return }
        problem = nil
        let now = UInt64(max(0, Date.now.timeIntervalSince1970 * 1000))
        mode = SigningMode(confirm: confirm, updatedMs: max(now, mode.updatedMs + 1))
        Feedback.shared.touch(.select)
        Task { await tell(fleet) }
    }

    /// Asks the computers in turn: the first whose app is open makes it, and
    /// passes it on to the others.
    func make(_ fleet: Fleet, devices: [String]) {
        guard work == nil else { return }
        work = .making
        problem = nil
        Task {
            var failure: String?
            for device in devices {
                guard case .known = computers[device] else { continue }
                do {
                    let shared = try await fleet.call(device) { client, token in
                        try await client.makeSharedSigningKey(bearer: token)
                    }
                    computers[device] = .known(shared)
                    failure = nil
                    break
                } catch { failure = error.localizedDescription }
            }
            if let failure { problem = failure }
            work = nil
            await load(fleet, devices: devices)
            if key == nil, problem == nil {
                problem = String(localized: "Open Sheprd on one of your computers, then try again.")
            }
        }
    }

    func remove(_ fleet: Fleet, devices: [String]) {
        guard work == nil else { return }
        work = .removing
        problem = nil
        Task {
            await each(devices, fleet) { client, token in try await client.removeSharedSigningKey(bearer: token) }
            work = nil
        }
    }

    /// Passes the choice to each computer that has an earlier one.
    private func tell(_ fleet: Fleet) async {
        let mode = mode
        guard mode.updatedMs > 0 else { return }
        let behind = computers.compactMap { device, state in
            if case let .known(shared) = state, shared.mode != mode { device } else { nil }
        }
        await each(behind, fleet) { client, token in try await client.setSigningMode(mode, bearer: token) }
    }

    private func each(
        _ devices: [String], _ fleet: Fleet,
        _ ask: @escaping @Sendable (RemoteClient, String) async throws -> SharedSigning
    ) async {
        await withTaskGroup(of: Void.self) { group in
            for device in devices {
                group.addTask { await self.hear(device, fleet, ask) }
            }
        }
    }

    private func hear(
        _ device: String, _ fleet: Fleet,
        _ ask: @escaping @Sendable (RemoteClient, String) async throws -> SharedSigning
    ) async {
        do {
            let shared = try await fleet.call(device, ask)
            computers[device] = .known(shared)
            let latest = mode.latest(shared.mode)
            if latest != mode { mode = latest }
        } catch is CancellationError {
        } catch RemoteError.status(404, _) {
            computers[device] = .unsupported
        } catch {
            computers[device] = .offline
        }
    }

    #if DEBUG
    /// Computers to draw without one (`-signingDemo key`).
    func show(demo: [String: Computer], confirm: Bool) {
        computers = demo
        mode = SigningMode(confirm: confirm, updatedMs: 1)
    }
    #endif
}
