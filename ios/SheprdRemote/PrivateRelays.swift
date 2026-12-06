import Foundation
import os
import SheprdRemoteCore

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "relay")

/// The private relays the person added on this phone with a listen token
/// (`PrivateRelayTokens`), in the app's own keychain item, shared whole
/// with each paired computer (`PUT /api/relay/shared`), so it listens
/// there too. A computer that already has the current list is not asked
/// again until the list changes or the app starts over; removing the last
/// one still sends the empty list, which withdraws what was shared.
@MainActor
@Observable
final class PrivateRelays {
    private(set) var stored: PrivateRelayTokens
    /// Why the last share with a computer failed, for Settings.
    private(set) var lastError: String?
    var computers: () -> [Computer] = { [] }
    var relayOrigin: (String) -> String? = { _ in nil }

    private let sessions: Sessions
    /// The computers that have the current list, by fingerprint.
    @ObservationIgnored private var current: Set<Fingerprint> = []
    @ObservationIgnored private var sending: Set<Fingerprint> = []
    private static let account = "private-relays"
    /// Some computer may still hold a list this phone shared, so even an
    /// empty one is owed to it.
    private static let owedKey = "privateRelaysShared"

    init(sessions: Sessions) {
        self.sessions = sessions
        stored = (try? Keychain.read(Self.account, group: nil))
            .flatMap { $0 }
            .flatMap { try? JSONDecoder().decode(PrivateRelayTokens.self, from: $0) } ?? PrivateRelayTokens()
    }

    func token(for relay: RelayEndpoint) -> String? { stored.token(for: relay) }

    /// Keeps `token` for `relay` and shares it with every computer.
    func set(_ token: String, for relay: RelayEndpoint) throws(PrivateRelayTokens.Refusal) {
        var next = stored
        try next.set(token, for: relay)
        guard next != stored else { return }
        stored = next
        changed()
    }

    /// Forgets `relay`'s token, if it had one, and tells every computer.
    func remove(_ relay: RelayEndpoint) {
        var next = stored
        guard next.remove(relay) else { return }
        stored = next
        changed()
    }

    /// `computer` answers again: shares the list unless it has it.
    func online(_ computer: Computer) {
        Task { await share(with: computer) }
    }

    /// Shares the list with every computer that does not have it yet.
    func shareAll() async {
        for computer in computers() {
            await share(with: computer)
        }
    }

    private func changed() {
        do {
            try Keychain.write(JSONEncoder().encode(stored), account: Self.account, group: nil)
        } catch {
            lastError = "Could not keep the relay's token: \(error.localizedDescription)"
        }
        current = []
        UserDefaults.standard.set(true, forKey: Self.owedKey)
        Task { await shareAll() }
    }

    private func share(with computer: Computer) async {
        let offer = stored.offer
        guard !offer.relays.isEmpty || UserDefaults.standard.bool(forKey: Self.owedKey) else { return }
        let key = computer.fingerprint
        guard !current.contains(key), !sending.contains(key) else { return }
        sending.insert(key)
        defer { sending.remove(key) }
        do {
            let relay = relayOrigin(computer.device).map { [$0] } ?? []
            let session = try await sessions.session(for: computer, fallback: relay)
            try await session.client.shareRelays(offer, bearer: session.token)
            had(offer, computer)
        } catch RemoteError.status(404, _), RemoteError.status(405, _) {
            // A computer whose Sheprd predates this, or that cannot listen
            // on relays: nothing to share with it.
            had(offer, computer)
        } catch {
            log.error("could not share private relays with \(computer.name, privacy: .public): \(error.localizedDescription, privacy: .public)")
            lastError = "\(computer.name): \(error.localizedDescription)"
        }
    }

    /// `computer` has `offer`; once every computer has an empty one,
    /// nothing is owed any more.
    private func had(_ offer: PrivateRelayTokens.Offer, _ computer: Computer) {
        guard offer == stored.offer else { return }
        current.insert(computer.fingerprint)
        lastError = nil
        if offer.relays.isEmpty, computers().allSatisfy({ current.contains($0.fingerprint) }) {
            UserDefaults.standard.set(false, forKey: Self.owedKey)
        }
    }
}
