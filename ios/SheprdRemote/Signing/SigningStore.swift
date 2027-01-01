import CryptoKit
import Foundation
import SheprdRemoteCore

/// A commit waiting for this device, read and checked here.
struct PendingSignature: Identifiable, Equatable {
    let device: String
    let request: SigningRequest
    let object: SigningObject
    /// The changed files, when the objects sent prove them.
    let changes: [SignedChange]?
    /// The commit a tag names, when it was sent.
    let tagged: TaggedCommit?
    /// When the computer stops waiting, by this device's clock.
    let deadline: Date

    var id: String { request.id }
    var isTag: Bool { if case .tag = object.kind { true } else { false } }
    /// Silence stops it, rather than leaving it unsigned.
    var failsUnsigned: Bool { isTag || request.required == true }

    init?(device: String, request: SigningRequest, now: Date = .now) {
        guard let bytes = Data(base64Encoded: request.object), let object = SigningObject(bytes) else { return nil }
        self.device = device
        self.request = request
        self.object = object
        changes = SigningProof.changes(of: object, proof: request.proof)
        tagged = SigningProof.tagged(by: object, proof: request.proof)
        deadline = now.addingTimeInterval(Double(request.remainingMs) / 1000)
    }
}

/// Signing commits from this device (`docs/remote-signing-plan.md`): its
/// key, the computers that have it, what waits, and the answers.
@MainActor
@Observable
final class SigningStore {
    enum Step: Equatable {
        case idle
        case unlocking
        case sending
        case failed(String)
    }

    enum Enrollment: Equatable { case sending, enrolled, unsupported, failed(String) }

    private(set) var key: P256.Signing.PublicKey?
    private(set) var enrollments: [String: Enrollment] = [:]
    private(set) var pending: [PendingSignature] = []
    private(set) var step = Step.idle
    private(set) var log = SigningLog.load()
    /// The emails this person commits with. Until one is known, the first
    /// commit signed names it.
    var emails: [String] = UserDefaults.standard.stringArray(forKey: emailsKey) ?? [] {
        didSet { UserDefaults.standard.set(emails, forKey: Self.emailsKey) }
    }

    /// Put off by swiping the sheet away; a notification, or Settings, opens
    /// them again.
    private var putOff: Set<String> = []
    private static let emailsKey = "signing.emails"
    /// Computers that may hold this device's key, kept across launches: one
    /// that is away when the key is deleted is told once it is back.
    private var holders: Set<String> = Set(UserDefaults.standard.stringArray(forKey: holdersKey) ?? []) {
        didSet { UserDefaults.standard.set(holders.sorted(), forKey: Self.holdersKey) }
    }
    private static let holdersKey = "signing.holders"
    /// Counts the reads of each computer: checking a large commit takes a
    /// while, and what it finds must not replace what a later read found.
    private var reads: [String: Int] = [:]

    init() {
        key = (try? SigningKey.publicKey()) ?? nil
    }

    /// The request the sheet shows: the oldest not put off.
    var shown: PendingSignature? { pending.first { !putOff.contains($0.id) } }

    func isKnown(_ person: SigningObject.Person) -> Bool {
        emails.contains { $0.caseInsensitiveCompare(person.email) == .orderedSame }
    }

    /// Shows request `id` again, as its notification was tapped.
    func open(_ id: String) { putOff.remove(id) }

    /// Whether the sheet shows the request a notification is about.
    func shows(_ pane: String) -> Bool {
        shown.map { $0.id == SealedAlert.signatureRequest(pane: pane) } ?? false
    }

    func putOff(_ id: String) {
        guard step != .unlocking, step != .sending else { return }
        putOff.insert(id)
        step = .idle
    }

    // MARK: Following computers

    /// Gives this device's key to each computer online that lacks it, and
    /// reads what waits there. Runs again when a computer connects or says
    /// its waiting commits changed.
    func follow(_ fleet: Fleet, computers: [String], waiting: [String: [String]]) async {
        guard let key else {
            // Away when signing ended here: it still has a key that is gone.
            await withdraw(from: computers.filter { holders.contains($0) || waiting[$0] != nil }, fleet: fleet)
            return
        }
        let mine = Base64URL.encode(key.x963Representation)
        await withTaskGroup(of: Void.self) { group in
            for device in computers {
                group.addTask { await self.read(device, mine: mine, fleet: fleet) }
            }
        }
    }

    /// Has each of `computers` forget this device's key. One that does not
    /// answer stays among `holders`, to be told when it is next online.
    private func withdraw(from computers: [String], fleet: Fleet) async {
        await withTaskGroup(of: Void.self) { group in
            for device in computers {
                group.addTask { await self.withdraw(from: device, fleet: fleet) }
            }
        }
    }

    private func withdraw(from device: String, fleet: Fleet) async {
        guard key == nil else { return }
        do {
            try await fleet.call(device) { client, token in try await client.forgetSigningKey(bearer: token) }
        } catch RemoteError.status(404, _) {
            // Too old to hold a key.
        } catch {
            return
        }
        // A key made meanwhile may be there by now.
        if key == nil { holders.remove(device) }
    }

    private func read(_ device: String, mine: String, fleet: Fleet) async {
        let turn = reads[device, default: 0] + 1
        reads[device] = turn
        if enrollments[device] != .enrolled { enrollments[device] = .sending }
        do {
            var waiting = try await fleet.call(device) { client, token in
                try await client.signingRequests(bearer: token)
            }
            // Deleted or made anew while this asked: the old key goes nowhere.
            guard key.map({ Base64URL.encode($0.x963Representation) }) == mine else { return }
            // Before it is sent: the answer may be lost though the key arrived.
            holders.insert(device)
            if waiting.key != mine {
                try await fleet.call(device) { client, token in
                    try await client.enrollSigningKey(mine, bearer: token)
                }
                waiting.requests = []
                // Deleted while it was on its way, perhaps after this
                // computer was told to forget it.
                guard key != nil else {
                    holders.insert(device)
                    return await withdraw(from: device, fleet: fleet)
                }
            }
            guard reads[device] == turn else { return }
            enrollments[device] = .enrolled
            // Off the main thread: proving a large commit's files takes a while.
            let held = Set(pending.map(\.id))
            let new = waiting.requests.filter { !held.contains($0.id) }
            let read = await Task.detached(priority: .userInitiated) {
                new.compactMap { PendingSignature(device: device, request: $0) }
            }.value
            // Deleted meanwhile, nothing here can sign them; read again
            // meanwhile, these are out of date.
            guard key != nil, reads[device] == turn else { return }
            take(waiting.requests, read: read, from: device)
        } catch is CancellationError {
        } catch RemoteError.status(404, _) {
            guard reads[device] == turn else { return }
            enrollments[device] = .unsupported
        } catch {
            guard reads[device] == turn else { return }
            enrollments[device] = .failed(error.localizedDescription)
        }
    }

    private func take(_ requests: [SigningRequest], read: [PendingSignature], from device: String) {
        let now = Date.now
        for gone in pending where gone.device == device && !requests.contains(where: { $0.id == gone.id }) {
            // Answered requests were logged as they were answered.
            if gone.deadline.timeIntervalSince(now) < 5 { record(gone, gone.failsUnsigned ? .expired : .unsigned) }
        }
        let kept = pending.filter { $0.device != device }
        // Read once: the same request keeps its deadline and its checks.
        let known = Dictionary((pending + read).map { ($0.id, $0) }) { first, _ in first }
        let next = (kept + requests.compactMap { known[$0.id] }).sorted { $0.deadline < $1.deadline }
        if next != pending { pending = next }
        putOff.formIntersection(next.map(\.id))
    }

    // MARK: Answers

    func sign(_ one: PendingSignature, fleet: Fleet) {
        guard start(.unlocking) else { return }
        let files = one.changes.map { $0.count == 1 ? String(localized: "1 file") : String(localized: "\($0.count) files") }
        let subject = one.object.subject.count > 80 ? one.object.subject.prefix(80) + "…" : one.object.subject[...]
        let reason = [String(localized: "Sign “\(String(subject))”"), files].compactMap(\.self).joined(separator: ", ")
        Task {
            do {
                let signature = try await SigningKey.sign(one.object, reason: reason)
                step = .sending
                await send(.sign(signature), for: one, fleet: fleet)
            } catch SigningKey.Failure.cancelled {
                step = .idle
            } catch {
                fail(error.localizedDescription)
            }
        }
    }

    func deny(_ one: PendingSignature, fleet: Fleet) {
        guard start(.sending) else { return }
        Task { await send(.deny, for: one, fleet: fleet) }
    }

    private func start(_ next: Step) -> Bool {
        guard step != .unlocking, step != .sending else { return false }
        step = next
        return true
    }

    private func fail(_ message: String) {
        step = .failed(message)
        Feedback.shared.touch(.stop)
    }

    private func send(_ decision: SigningDecision, for one: PendingSignature, fleet: Fleet) async {
        do {
            let outcome = try await fleet.call(one.device) { client, token in
                try await client.decideSigning(one.id, decision, bearer: token)
            }
            switch outcome {
            case .signed:
                record(one, .signed)
                if emails.isEmpty { emails = [one.object.committer.email] }
                finish(one)
            case .denied:
                record(one, .denied)
                finish(one)
            case .gone:
                fail(String(localized: "\(one.request.computer) no longer waits for this one: it was answered elsewhere, or its time ran out."))
            case .unverified:
                fail(String(localized: "\(one.request.computer) did not accept the signature. Delete this device’s key in Settings > Commit Signing, then set it up again."))
            }
        } catch {
            fail(error.localizedDescription)
        }
    }

    private func finish(_ one: PendingSignature) {
        Feedback.shared.touch(.send)
        pending.removeAll { $0.id == one.id }
        step = .idle
    }

    private func record(_ one: PendingSignature, _ outcome: SigningLog.Outcome) {
        log.add(.init(
            id: one.id, date: .now, outcome: outcome, subject: one.object.subject,
            computer: one.request.computer, repository: one.request.repository
        ))
    }

    // MARK: The key

    /// Makes this device's key. `follow` then gives it to each computer.
    func makeKey() throws {
        key = try SigningKey.make()
        enrollments = [:]
    }

    /// Ends signing from this device: each computer online forgets the key
    /// now, and one that is away once it is back (`follow`).
    func removeKey(_ fleet: Fleet, computers: [String]) async throws {
        try SigningKey.delete()
        key = nil
        pending = []
        enrollments = [:]
        await withdraw(from: computers.filter(holders.contains), fleet: fleet)
    }

    #if DEBUG
    /// Commits to draw without a computer (`-signingDemo`).
    func show(demo: [PendingSignature]) { pending = demo }

    /// A key that signs nothing, for Settings > Commit Signing.
    func show(demoKey: P256.Signing.PublicKey) { key = demoKey }
    #endif
}
