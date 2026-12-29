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

    private var title: String {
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
        alert(model.noticeTitle ?? "Not sent", isPresented: Binding(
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
    /// Closes what a row offered, once however often it is asked. The row
    /// shows it is closing until the computer's next home takes it off the
    /// lists. A refusal is told on the screen of `refusals` while that shows,
    /// else as the app's notice. `send` stands in for the computer in tests.
    func close(
        _ target: CloseTarget, refusals: CloseRefusals? = nil,
        send: (@MainActor (CloseTarget) async throws -> Void)? = nil
    ) {
        guard closing.insert(target.id).inserted else { return }
        Task {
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
