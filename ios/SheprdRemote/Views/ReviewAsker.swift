import MetricKit
import SheprdRemoteCore
import StoreKit
import SwiftUI

extension ReviewPrompt {
    /// Changes the saved counts, and returns them.
    @MainActor @discardableResult
    static func update(_ change: (inout ReviewPrompt) -> Void) -> ReviewPrompt {
        let defaults = UserDefaults.standard
        let saved = defaults.data(forKey: key).flatMap { try? JSONDecoder().decode(ReviewPrompt.self, from: $0) }
        var prompt = saved ?? ReviewPrompt()
        change(&prompt)
        if prompt != saved, let data = try? JSONEncoder().encode(prompt) { defaults.set(data, forKey: key) }
        return prompt
    }
}

extension View {
    /// Asks the App Store for its rating prompt when someone who uses
    /// Sheprd often comes back to Home from a finished chat with nothing
    /// waiting on them (`ReviewPrompt`). `open` is every screen over the
    /// tabs, and `calm` that Home shows with nothing over it.
    func asksForReview(open: [Route], calm: Bool) -> some View {
        modifier(ReviewAsker(open: open, calm: calm))
    }
}

private struct ReviewAsker: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(\.requestReview) private var requestReview
    @Environment(\.scenePhase) private var scenePhase
    let open: [Route]
    let calm: Bool
    @State private var asking: Task<Void, Never>?

    /// Home stands still this long before the prompt may cover it.
    private static let settle = Duration.milliseconds(900)

    func body(content: Content) -> some View {
        content
            .onChange(of: scenePhase, initial: true) { _, phase in
                if phase == .active, !model.computers.isEmpty { ReviewPrompt.update { $0.used() } }
                if phase != .active { asking?.cancel() }
            }
            .onChange(of: calm) { _, calm in
                if !calm { asking?.cancel() }
            }
            .onChange(of: open) { before, after in left(before, for: after) }
            // Counts even if the computer is back before the person leaves
            // the chat. Only in front: links also close in the background.
            .onChange(of: unreachable) { before, after in
                guard scenePhase == .active, !after.isSubset(of: before) else { return }
                ReviewPrompt.update { $0.hadTrouble() }
            }
    }

    /// The open chats' computers that can't be reached.
    private var unreachable: Set<String> {
        guard !model.fleet.demo else { return [] }
        let reading = Set(Self.chats(open).map(\.device))
        return Set(model.fleet.signals.connections.compactMap { link -> String? in
            guard reading.contains(link.id), case .offline = link.presentedStatus else { return nil }
            return link.id
        })
    }

    /// Counts the chats closed, then asks once Home has settled.
    private func left(_ before: [Route], for after: [Route]) {
        guard !model.fleet.demo else { return }
        let kept = Self.chats(after)
        let closed = Self.chats(before).filter { !kept.contains($0) }.map { model.fleet.chatLeft($0) }
        guard !closed.isEmpty else { return }
        ReviewPrompt.update { prompt in
            for chat in closed {
                switch chat {
                case .finished: prompt.readFinishedChat()
                case .lost: prompt.hadTrouble()
                case .other: break
                }
            }
        }
        guard calm, closed.contains(.finished) else { return }
        asking?.cancel()
        asking = Task {
            try? await Task.sleep(for: Self.settle)
            guard !Task.isCancelled, ReviewPrompt.update({ _ in }).due(), await Self.takesReviews(),
                  !Task.isCancelled, model.fleet.signals.waiting == 0 else { return }
            ReviewPrompt.update { $0.didAsk() }
            requestReview()
        }
    }

    /// TestFlight never shows the prompt, so asking there would only spend
    /// the wait before a tester who moves to the App Store is asked.
    private static func takesReviews() async -> Bool {
        guard let app = try? await AppTransaction.shared else { return true }
        return app.unsafePayloadValue.environment != .sandbox
    }

    private static func chats(_ routes: [Route]) -> [PaneKey] {
        routes.compactMap { route -> PaneKey? in
            guard case let .chat(key, _) = route else { return nil }
            return key
        }
    }
}

/// How a chat stood when the person left it.
enum ChatLeft { case finished, lost, other }

extension Fleet {
    func chatLeft(_ key: PaneKey) -> ChatLeft {
        guard let machine = machines.first(where: { $0.id == key.device }) else { return .other }
        switch machine.presentedStatus {
        case .online: break
        case .offline: return .lost
        case .connecting, .relayBanned, .revoked, .outdated: return .other
        }
        if let chat = chatItems.first(where: { $0.key == key }) {
            return !chat.needsYou && !chat.working && Self.finished(chat.chat.status) ? .finished : .other
        }
        // An agent in a terminal, opened as a chat.
        let terminal = agentTerminals.first { $0.computer.device == key.device && $0.terminal.agentPane?.pane == key.pane }
        return Self.finished(terminal?.agent?.status) ? .finished : .other
    }

    private static func finished(_ status: Home.AgentStatus?) -> Bool { status == .done || status == .idle }
}

/// Holds the rating prompt back after a crash, which iOS reports the next
/// time the app runs.
final class CrashReports: NSObject, MXMetricManagerSubscriber, Sendable {
    static let shared = CrashReports()

    func start() { MXMetricManager.shared.add(self) }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        let crashes = payloads.filter { $0.crashDiagnostics?.isEmpty == false }
        guard let last = crashes.map(\.timeStampEnd).max() else { return }
        Task { @MainActor in ReviewPrompt.update { $0.hadTrouble(at: last) } }
    }
}
