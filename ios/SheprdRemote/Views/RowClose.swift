import SheprdRemoteCore
import SwiftUI

/// What a row's swipe or long press may close: a chat's pane, which stops
/// its agent, or a terminal tab with whatever runs in it.
enum CloseTarget: Hashable, Identifiable {
    case chat(PaneKey, title: String)
    case tab(PaneKey, title: String)

    var id: Self { self }

    private var title: String {
        switch self {
        case let .chat(_, title), let .tab(_, title): title.isEmpty ? String(localized: "this tab") : title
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

extension View {
    /// A red Close at the row's trailing edge. It only asks, in a dialog
    /// that points at this row, and closes once the person confirms. Why the
    /// computer refused goes to `problem`, which the row's screen tells
    /// (`closeProblem`), as the row may have scrolled away by then.
    func closeSwipe(_ target: CloseTarget?, problem: Binding<String?>) -> some View {
        modifier(CloseSwipe(target: target, problem: problem))
    }

    /// Says why a row did not close. On the screen rather than through the
    /// model's notice, whose alert stays behind a sheet such as the iPad's
    /// workspace.
    func closeProblem(_ problem: Binding<String?>) -> some View {
        alert("It did not close", isPresented: Binding(get: { problem.wrappedValue != nil }, set: { if !$0 { problem.wrappedValue = nil } })) {
        } message: {
            Text(problem.wrappedValue ?? "")
        }
    }
}

private struct CloseSwipe: ViewModifier {
    @Environment(AppModel.self) private var model
    let target: CloseTarget?
    @Binding var problem: String?
    /// What the swipe asked to close, waiting for confirmation.
    @State private var asked: CloseTarget?

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .trailing) {
                if let target {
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
                Button(target.button, role: .destructive) { close(target) }
            } message: { target in
                Text(target.message)
            }
    }

    private func close(_ target: CloseTarget) {
        Task {
            do { try await model.close(target) } catch { problem = error.localizedDescription }
        }
    }
}

extension AppModel {
    /// Closes what a row offered; it leaves the lists with the computer's
    /// next home.
    func close(_ target: CloseTarget) async throws {
        switch target {
        case let .chat(key, _): try await fleet.closeChatPane(key)
        case let .tab(key, _): try await fleet.closeTab(key)
        }
    }
}
