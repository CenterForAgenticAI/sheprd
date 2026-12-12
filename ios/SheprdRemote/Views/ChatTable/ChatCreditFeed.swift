import Foundation
import Observation
import SheprdRemoteCore

/// A chat's plan credit, read from its computer while the chat is open:
/// when it opens, when its model, thinking level, or answering changes,
/// a pause after the draft changes while the chat is idle, and otherwise
/// every `every`. A failed read keeps what was read; a computer too old to
/// answer shows nothing. Demo and sample chats show `DemoData`'s numbers.
@MainActor
@Observable
final class ChatCreditFeed {
    /// The last good read; nil while nothing is known.
    private(set) var credit: ChatCredit?
    /// A suggestion the person used, hidden until another one comes.
    private(set) var spent: ChatCredit.Suggestion?

    /// The suggestion to show, unless it was used.
    var suggestion: ChatCredit.Suggestion? {
        guard let suggestion = credit?.suggestion, suggestion != spent else { return nil }
        return suggestion
    }

    /// The pause after typing before the draft is read.
    static let draftPause: Duration = .milliseconds(600)
    /// How often an open chat reads its credit again with nothing changed.
    static let every: Duration = .seconds(30)

    @ObservationIgnored private let key: PaneKey
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var trigger: ChatCreditTrigger?
    @ObservationIgnored private var draft = ""
    @ObservationIgnored private var reading: Task<Void, Never>?
    @ObservationIgnored private var pause: Task<Void, Never>?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    @ObservationIgnored private var readAt: ContinuousClock.Instant?
    /// The computer answered 404: its Sheprd has no credit yet.
    @ObservationIgnored private var tooOld = false

    init(key: PaneKey) {
        self.key = key
    }

    /// Whether the chat's numbers are made up here rather than read.
    private var demo: Bool { key.device == PaneKey.sample.device || DemoFleet.owns(key.device) }

    func start(model: AppModel) {
        self.model = model
        ticking?.cancel()
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.every)
                guard let self, !Task.isCancelled else { return }
                if let readAt = self.readAt, ContinuousClock.now - readAt < Self.every { continue }
                self.read()
            }
        }
    }

    /// The chat closed: nothing more is read, and a read under way stops.
    func stop() {
        for task in [reading, pause, ticking] { task?.cancel() }
        reading = nil
        pause = nil
        ticking = nil
        trigger = nil
        model = nil
    }

    /// The chat's model, thinking level, or answering changed: reads again
    /// at once.
    func update(_ next: ChatCreditTrigger) {
        guard next != trigger else { return }
        trigger = next
        pause?.cancel()
        read()
    }

    /// The composer's draft changed: reads again after a pause, while the
    /// chat is idle, so a light or deep task can be suggested.
    func draftChanged(_ text: String) {
        guard text != draft else { return }
        draft = text
        guard trigger?.working == false else { return }
        pause?.cancel()
        pause = Task { [weak self] in
            try? await Task.sleep(for: Self.draftPause)
            guard !Task.isCancelled else { return }
            self?.read()
        }
    }

    /// Use was tapped: the suggestion goes at once, before the chat
    /// shows the new choice.
    func used(_ suggestion: ChatCredit.Suggestion) {
        spent = suggestion
    }

    private func read() {
        guard let model, trigger != nil, !tooOld else { return }
        // Only an idle chat's draft is read; one answering gets no suggestion.
        let draft = trigger?.working == true ? "" : draft
        readAt = .now
        if demo {
            credit = DemoData.chatCredit(draft: draft)
            return
        }
        reading?.cancel()
        let key = key
        reading = Task { [weak self] in
            do {
                let credit = try await model.fleet.call(key.device) { client, token in
                    try await client.chatCredit(pane: key.pane, draft: draft, bearer: token)
                }
                guard !Task.isCancelled else { return }
                self?.credit = credit
            } catch RemoteError.status(404, _) {
                self?.tooOld = true
                self?.credit = nil
            } catch {
                // Offline, cancelled, or refused: what was read stands.
            }
        }
    }
}
