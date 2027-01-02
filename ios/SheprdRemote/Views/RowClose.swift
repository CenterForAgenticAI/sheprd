import SheprdRemoteCore
import SwiftUI

/// What a row's swipe or long press may close: a chat's pane, which stops
/// its agent, or a terminal tab with whatever runs in it.
enum CloseTarget: Hashable, Identifiable {
    case chat(PaneKey, title: String)
    case tab(id: TerminalItem.ID, pane: PaneKey, title: String)

    /// A split tab keeps its identity when focus moves. Only the request
    /// needs the pane that was focused when the person asked to close it.
    enum ID: Hashable {
        case chat(PaneKey)
        case tab(TerminalItem.ID)
    }

    var id: ID {
        switch self {
        case let .chat(key, _): .chat(key)
        case let .tab(id, _, _): .tab(id)
        }
    }

    var title: String {
        switch self {
        case let .chat(_, title), let .tab(_, _, title): title.isEmpty ? String(localized: "this tab") : title
        }
    }

    var question: String { String(localized: "Close \(title)?") }

    var button: String {
        switch self {
        case .chat: String(localized: "Close Chat")
        case .tab: String(localized: "Close Tab")
        }
    }

    var message: String {
        switch self {
        case .chat: String(localized: "Its pane closes in Sheprd and the agent stops.")
        case .tab: String(localized: "The tab closes in Sheprd with everything running in it.")
        }
    }
}

/// Each confirmation gets its own token. An old timer or button must
/// never act on a second close of the same pane after an Undo.
struct PendingChatClose: Identifiable {
    let id = UUID()
    let key: PaneKey
    let title: String
    let deadline: ContinuousClock.Instant
    let window: Duration

    var remaining: Double {
        guard window > .zero else { return 0 }
        return ContinuousClock.now.duration(to: deadline) / window
    }
}

private struct ChatCloseIdentity: Equatable {
    let connection: UUID?
    let workspace: String
    let tab: String
    let epoch: String?
    let thread: String?
}

/// Why a screen's rows did not close. A close can outlive its screen, whose
/// refusals then go to the app's notice.
@MainActor
@Observable
final class CloseRefusals {
    var reason: String?
    @ObservationIgnored var shown = false
}

extension EnvironmentValues {
    /// The row's close is on its way, which its label shows.
    @Entry var rowCloses = false
}

extension View {
    /// A red Close at the row's trailing edge. It only asks, in a dialog
    /// that points at this row, and closes once the person confirms.
    /// `refusals` are the row's screen's (`tellsCloseRefusals`), as the row
    /// may have scrolled away by the time its computer refuses.
    func closeSwipe(_ target: CloseTarget?, refusals: CloseRefusals) -> some View {
        modifier(CloseSwipe(target: target, refusals: refusals))
    }

    /// Says why a row did not close: over this screen, whatever sheet or
    /// window it is in, or as the app's notice once the person left it.
    func tellsCloseRefusals(_ refusals: CloseRefusals) -> some View {
        modifier(CloseRefusalAlert(refusals: refusals))
    }

    /// The app's notice (`AppModel.notice`), for the window and for each
    /// sheet that covers it; `active` on the one in front only.
    func noticeAlert(_ model: AppModel, when active: Bool = true) -> some View {
        overlay(alignment: .top) {
            let pending = model.pendingChatCloses
            if active, !LockState.shared.hidesNames, let first = pending.first {
                TimelineView(.periodic(from: .now, by: 0.25)) { _ in
                    ToastCapsule(
                        lead: .symbol("bubble.left", .accentColor),
                        title: pending.count == 1 ? String(localized: "Closing chat…") : String(localized: "Closing \(pending.count) chats…"),
                        progress: first.remaining,
                        action: SurfaceAction(label: pending.count == 1 ? String(localized: "Undo") : String(localized: "Undo all")) {
                            for close in pending { model.undoChatClose(close) }
                        }
                    ) { Text(first.title).lineLimit(1) }
                }
                .padding(.horizontal, Tokens.Space.xl)
                .padding(.top, Tokens.Space.m)
            }
        }
        .alert(model.noticeTitle ?? "Not sent", isPresented: Binding(
            get: { active && model.notice != nil },
            set: { if !$0, active { model.notice = nil; model.noticeTitle = nil } }
        )) {
        } message: {
            Text(model.notice ?? "")
        }
    }
}

private struct CloseSwipe: ViewModifier {
    @Environment(AppModel.self) private var model
    let target: CloseTarget?
    let refusals: CloseRefusals
    /// What the swipe asked to close, waiting for confirmation.
    @State private var asked: CloseTarget?

    func body(content: Content) -> some View {
        let closing = target.map { model.closing.contains($0.id) } ?? false
        content
            .environment(\.rowCloses, closing)
            .swipeActions(edge: .trailing) {
                if let target, !closing {
                    Button { asked = target } label: { Label("Close", systemImage: "xmark") }
                        .tint(.red)
                }
            }
            // On the row, not its list: the dialog points at the middle of
            // the view it is attached to.
            .confirmationDialog(
                asked?.question ?? "",
                isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }),
                titleVisibility: .visible,
                presenting: asked
            ) { target in
                Button(target.button, role: .destructive) { model.close(target, refusals: refusals) }
            } message: { target in
                Text(target.message)
            }
    }
}

private struct CloseRefusalAlert: ViewModifier {
    @Environment(AppModel.self) private var model
    let refusals: CloseRefusals

    func body(content: Content) -> some View {
        content
            .alert("It did not close", isPresented: Binding(get: { refusals.reason != nil }, set: { if !$0 { refusals.reason = nil } })) {
            } message: {
                Text(refusals.reason ?? "")
            }
            .onAppear { refusals.shown = true }
            .onDisappear {
                refusals.shown = false
                // Refused while the screen was on its way out.
                if let reason = refusals.reason {
                    refusals.reason = nil
                    model.tellNotClosed(reason)
                }
            }
    }
}

extension AppModel {
    func undoChatClose(_ pending: PendingChatClose) {
        guard let index = pendingChatCloses.firstIndex(where: { $0.id == pending.id }) else { return }
        pendingChatCloses.remove(at: index)
        closing.remove(.chat(pending.key))
    }

    func keepChatOpen(_ key: PaneKey) {
        if let pending = pendingChatCloses.first(where: { $0.key == key }) { undoChatClose(pending) }
    }

    private func chatCloseIdentity(_ key: PaneKey) -> ChatCloseIdentity? {
        guard let machine = fleet.machines.first(where: { $0.id == key.device }),
              !machine.stale, case .online = machine.status,
              let home = machine.home else { return nil }
        for workspace in home.workspaces {
            if let chat = workspace.chats.first(where: { $0.pane == key.pane }) {
                return ChatCloseIdentity(
                    connection: machine.connectionID, workspace: workspace.id, tab: chat.tab,
                    epoch: chat.summary?.epoch, thread: chat.summary?.threadID
                )
            }
        }
        return nil
    }

    /// Closes what a row offered, once however often it is asked. The row
    /// shows it is closing until the computer's next home takes it off the
    /// lists. A refusal is told on the screen of `refusals` while that shows,
    /// else as the app's notice. `send` stands in for the computer in tests.
    func close(
        _ target: CloseTarget, refusals: CloseRefusals? = nil,
        undoWindow: Duration = .seconds(10),
        send: (@MainActor (CloseTarget) async throws -> Void)? = nil
    ) {
        guard closing.insert(target.id).inserted else { return }
        if case let .chat(key, _) = target {
            guard let expected = chatCloseIdentity(key) else {
                closing.remove(target.id)
                tellNotClosed(String(localized: "Chat unavailable. Reconnect and try again."))
                return
            }
            let deadline = ContinuousClock.now + undoWindow
            let pending = PendingChatClose(key: key, title: target.title, deadline: deadline, window: undoWindow)
            pendingChatCloses.append(pending)
            Task {
                try? await Task.sleep(until: deadline, clock: .continuous)
                guard let index = pendingChatCloses.firstIndex(where: { $0.id == pending.id }) else { return }
                pendingChatCloses.remove(at: index)
                // Never send a delayed kill after suspension, reconnection or pane reuse.
                guard !Task.isCancelled, ContinuousClock.now < deadline + .seconds(2),
                      expected == chatCloseIdentity(key) else {
                    closing.remove(target.id)
                    tellNotClosed(String(localized: "The chat or connection changed. Check the chat and try again."))
                    return
                }
                await finishClose(target, refusals: refusals, send: send)
            }
        } else {
            Task { await finishClose(target, refusals: refusals, send: send) }
        }
    }

    private func finishClose(
        _ target: CloseTarget, refusals: CloseRefusals?,
        send: (@MainActor (CloseTarget) async throws -> Void)?
    ) async {
        defer { closing.remove(target.id) }
        do {
            #if DEBUG
            // `-slowClose SECONDS` holds a close back, as a slow link does.
            let slow = UserDefaults.standard.double(forKey: "slowClose")
            if slow > 0 { try await Task.sleep(for: .seconds(slow)) }
            #endif
            if let send { try await send(target) } else { try await sendClose(target) }
        } catch {
            if let refusals, refusals.shown {
                refusals.reason = error.localizedDescription
            } else {
                tellNotClosed(error.localizedDescription)
            }
            return
        }
        // A computer that went quiet does not hold the row for good.
        for _ in 0..<50 where lists(target) {
            try? await Task.sleep(for: .milliseconds(200))
        }
    }

    fileprivate func tellNotClosed(_ reason: String) {
        noticeTitle = String(localized: "It did not close")
        notice = reason
    }

    private func sendClose(_ target: CloseTarget) async throws {
        switch target {
        case let .chat(key, _): try await fleet.closeChatPane(key)
        case let .tab(_, key, _): try await fleet.closeTab(key)
        }
    }

    private func lists(_ target: CloseTarget) -> Bool {
        switch target.id {
        case let .chat(key): fleet.chatItems.contains { $0.key == key }
        case let .tab(id): fleet.terminalItems.contains { $0.id == id }
        }
    }
}
