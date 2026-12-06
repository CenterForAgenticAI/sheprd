import CryptoKit
import DeviceCheck
import Foundation
import SheprdRemoteCore

/// This phone's side of the Sheprd push relay (`docs/apns-relay-plan.md`),
/// in the main app only: it attests with App Attest for a credential, keeps
/// it in the app's own keychain item, attests again a week before it runs
/// out, and makes handles, each a push token sealed with the credential to
/// the push relay's key, which the computers get in place of tokens.
///
/// Nothing here runs while the setting is off: no attestation, no call to
/// the push relay, no handle. Turning it off revokes the handles this phone
/// made and forgets the credential.
@MainActor
@Observable
final class PushRelayAccess {
    enum Failure: Error, LocalizedError {
        /// App Attest is not available, as on the simulator.
        case unsupported
        /// The push relay answered with an error status and its outcome.
        case refused(status: Int, outcome: String?)
        case malformed

        var errorDescription: String? {
            switch self {
            case .unsupported:
                "This device cannot prove the app is genuine (App Attest), which the push relay needs."
            case let .refused(status, outcome):
                "The push relay refused this phone (\(outcome ?? "HTTP \(status)"))."
            case .malformed:
                "The push relay sent an answer this app cannot read."
            }
        }
    }

    /// What the app keeps: the credential, and every handle it made that
    /// the push relay may still take, so they can be reused while their
    /// token lasts and revoked when the setting goes off. Handles made with
    /// an earlier credential stay until that credential expires: a computer
    /// that missed the newer registration still holds one.
    private struct Stored: Codable {
        var credential: PushRelayCredential?
        var handles = PushRelayHandles()
    }

    private static let account = "push-relay"

    /// This build's push relay: the sandbox one for Xcode builds.
    let environment = PushRelayEnvironment(
        provisioningProfile: Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision")
            .flatMap { try? Data(contentsOf: $0) }
    )
    private(set) var lastError: String?
    private var stored: Stored
    private var attesting: Task<PushRelayCredential, any Error>?
    func retire(group: String) async {
        await revoke(stored.handles.live(at: Date(), group: group), in: environment)
    }

    /// The push relay refused a handle made with the current credential:
    /// attest again before making more, rather than wait for renewal.
    private var renewNow = false

    init() {
        stored = (try? Keychain.read(Self.account, group: nil))
            .flatMap { $0 }
            .flatMap { try? JSONDecoder().decode(Stored.self, from: $0) } ?? Stored()
    }

    var credential: PushRelayCredential? { stored.credential }

    /// A credential to make handles with, attesting first when there is
    /// none or it nears its end. `nil` while the setting is off, or when
    /// attesting failed and no credential is still good.
    func usableCredential(at now: Date = Date()) async -> PushRelayCredential? {
        guard PushRelaySetting.isOn else { return nil }
        let current = stored.credential.flatMap { $0.environment == environment ? $0 : nil }
        if let current, !renewNow, !current.needsRenewal(at: now) { return current }
        do {
            let task = attesting ?? Task { try await attest() }
            attesting = task
            defer { attesting = nil }
            let credential = try await task.value
            // The setting may have gone off while attesting.
            guard PushRelaySetting.isOn else { return nil }
            stored.credential = credential
            stored.handles.dropExpired(now: now)
            renewNow = false
            save()
            lastError = nil
            return credential
        } catch {
            lastError = error.localizedDescription
            return current.flatMap { $0.isValid(at: now) ? $0 : nil }
        }
    }

    /// The handle for `token` of `kind` under `credential` that `holder`
    /// gets: the one made for it before, or a new one. Each pairing gets
    /// its own, as a computer revokes the handles it holds when it drops
    /// this phone.
    func handle(
        for token: String, kind: PushRelayKind, credential: PushRelayCredential,
        holder: PushRelayHolder, group: String? = nil, slot: String? = nil
    ) -> String? {
        // The setting may have gone off while a sync waited: a handle made
        // now would miss `turnedOff`'s revocations.
        guard PushRelaySetting.isOn else { return nil }
        let key = PushRelayHandles.key(
            kind: kind, token: token, credential: credential.credential, holder: holder, group: group, slot: slot
        )
        if let made = stored.handles.handle(forKey: key) { return made }
        guard let handle = try? credential.handle(token: token, kind: kind, group: group, slot: slot) else { return nil }
        let made = PushRelayHandles.Made(
            key: key, handle: handle, group: group, holder: holder.name, expires: credential.expires
        )
        let evicted = stored.handles.add(made, now: Date())
        save()
        // One forgotten while it still works could not be revoked later, so
        // it is revoked now; the computer holding it has a newer one.
        if !evicted.isEmpty {
            let environment = credential.environment
            Task { await revoke(evicted, in: environment) }
        }
        return handle
    }

    /// The push relay answered `gone` for `handle`: forgets it, so the next
    /// lookup makes a new one rather than hand out a revoked handle again,
    /// and revokes it, as `gone` may have been APNs's and a forgotten
    /// handle could not be revoked later.
    func gone(_ handle: String) {
        forgot(stored.handles.forget(handle: handle, now: Date()))
    }

    /// The push relay answered `gone` for a handle `holder` held: forgets
    /// and revokes every handle made for it, so its next registration gets
    /// new ones.
    func gone(holder: PushRelayHolder) {
        forgot(stored.handles.forget(holder: holder, now: Date()))
    }

    private func forgot(_ handles: [String]) {
        guard !handles.isEmpty else { return }
        save()
        // Revoking one the push relay already refuses is harmless.
        let environment = stored.credential?.environment ?? environment
        Task { await revoke(handles, in: environment) }
    }

    /// The push relay refused a handle this phone made (a test push's 403):
    /// the next sync attests again and sends new handles.
    func rejected() {
        renewNow = true
    }

    /// The setting went off: revokes every handle this phone made, so the
    /// push relay refuses them whichever computer still holds one, then
    /// forgets them and the credential. Best effort: a handle the push
    /// relay could not be told about still stops when its credential runs
    /// out, at most 30 days on, and the computers get tokens instead.
    func turnedOff() async {
        let made = stored.handles.live(at: Date())
        let environment = stored.credential?.environment ?? environment
        stored = Stored()
        renewNow = false
        try? Keychain.delete(Self.account, group: nil)
        lastError = nil
        await revoke(made, in: environment)
    }

    /// Posts `request` (a self test, `SelfTestPush`) to this build's push
    /// relay and reads its answer. Throws only when the push relay could
    /// not be reached or answered something unreadable.
    func push(_ request: SelfTestPush.Request) async throws -> PushRelayOutcome {
        do {
            let answer: Outcome = try await post(environment, "/v1/push", body: request)
            return PushRelayOutcome(status: 200, outcome: answer.outcome)
        } catch let Failure.refused(status, outcome) {
            return PushRelayOutcome(status: status, outcome: outcome)
        }
    }

    /// Revokes each of `handles`, stopping when the push relay limits this
    /// phone.
    private func revoke(_ handles: [String], in environment: PushRelayEnvironment) async {
        for handle in handles {
            do {
                let _: Empty = try await post(environment, "/v1/revoke", body: ["handle": handle])
            } catch Failure.refused(status: 429, _) {
                return
            } catch {
                continue
            }
        }
    }

    private func save() {
        do {
            try Keychain.write(JSONEncoder().encode(stored), account: Self.account, group: nil)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// `POST /v1/challenge`, App Attest over its SHA-256, then
    /// `POST /v1/attest`. Each challenge works once, and a new App Attest
    /// key is made each time, as renewal by assertion is not built yet.
    private func attest() async throws -> PushRelayCredential {
        let service = DCAppAttestService.shared
        guard service.isSupported else { throw Failure.unsupported }
        let environment = environment
        let challenge: Challenge = try await post(environment, "/v1/challenge", body: [String: String]())
        let keyId = try await service.generateKey()
        let hash = Data(SHA256.hash(data: Data(challenge.challenge.utf8)))
        let attestation = try await service.attestKey(keyId, clientDataHash: hash)
        let issued: PushRelayIssued = try await post(environment, "/v1/attest", body: [
            "attestation": attestation.base64EncodedString(),
            "challenge": challenge.challenge,
            "key_id": keyId,
        ])
        return try PushRelayCredential(issued, environment: environment)
    }

    private struct Challenge: Decodable {
        let challenge: String
    }

    private struct Empty: Decodable {}

    private struct Outcome: Decodable {
        let outcome: String
    }

    /// The push relay is on the public web with a public certificate, so
    /// the system's trust applies, not the computers' pinning.
    private func post<Answer: Decodable>(
        _ environment: PushRelayEnvironment,
        _ path: String,
        body: some Encodable
    ) async throws -> Answer {
        guard let url = environment.url(path) else { throw Failure.malformed }
        var request = URLRequest(url: url, timeoutInterval: 20)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(body)
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200 ..< 300).contains(status) else {
            throw Failure.refused(status: status, outcome: try? JSONDecoder().decode(Outcome.self, from: data).outcome)
        }
        if Answer.self == Empty.self, let empty = Empty() as? Answer { return empty }
        guard let answer = try? JSONDecoder().decode(Answer.self, from: data) else { throw Failure.malformed }
        return answer
    }
}
