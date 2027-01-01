import SheprdRemoteCore
import SwiftUI

extension Fleet {
    func liveChatSummary(_ key: PaneKey) -> Home.Summary? {
        guard let machine = machines.first(where: { $0.id == key.device }), machine.watching else { return nil }
        return machine.home?.workspaces.lazy.flatMap(\.chats).first { $0.pane == key.pane }?.summary
    }

    func screenDestination(_ url: URL, own: String) -> ScreenLink.Destination? {
        let rows = machines.lazy.filter(\.watching).flatMap { machine in
            (machine.home?.workspaces ?? []).lazy.flatMap(\.chats).map { row -> ScreenLink.Candidate in
                (row.summary, machine.id, row.pane)
            }
        }
        return ScreenLink.destination(url, own: own, among: machines.map(\.computer), chats: rows)
    }
}

extension AppModel {
    func openScreenLink(_ link: ScreenLink.Destination, in window: WindowRoutes? = nil) -> Bool {
        let route: Route
        if let id = link.thread {
            guard case let .chat(pane) = link.screen else { return false }
            route = .linkedChat(PaneKey(device: link.device, pane: pane), thread: id)
        } else if window == nil {
            return agents.open(link.screen, on: link.device, model: self)
        } else {
            guard let target = AgentControl.route(for: link.screen, on: link.device, fleet: fleet) else { return false }
            route = target
        }
        if let window { window.push(route) } else { pendingRoute = route }
        return true
    }
}

extension View {
    /// Opens a tapped `ScreenLink` on the computer `device`, the one whose
    /// chat shows it, or the other paired one it names; opens `SharedFileLink`s
    /// and workspace `FileLink`s from that computer; and leaves every other
    /// link to the handler further out, so put it inside `browsesLinks`.
    func opensScreenLinks(on device: String, pane: String? = nil) -> some View {
        modifier(ScreenLinkOpening(device: device, pane: pane))
    }
}

/// Pushes a route onto the stack of a window that shows one chat,
/// terminal, workspace, or changes of its own (iPad).
struct WindowRoutes: Sendable {
    let push: @MainActor @Sendable (Route) -> Void
}

extension EnvironmentValues {
    /// Set by a window of its own; `nil` in the app's main window, whose
    /// root view reads the pending routes.
    @Entry var windowRoutes: WindowRoutes?
}

private struct ScreenLinkOpening: ViewModifier {
    let device: String
    let pane: String?
    @State private var file: SharedFileLink?
    @State private var remoteFile: RemoteFileLinkRequest?
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var outer
    @Environment(\.windowRoutes) private var windowRoutes

    func body(content: Content) -> some View {
        content.environment(\.openURL, OpenURLAction { url in
            if let shared = SharedFileLink(url) {
                file = shared
                return .handled
            }
            if ScreenLink.screen(url) != nil {
                guard let destination = model.fleet.screenDestination(url, own: device) else {
                    model.message = "That link doesn’t match a single screen on your paired computers."
                    return .handled
                }
                // The person's own tap: no banner, and no need for "Let agents
                // open screens", which is about agents acting on their own.
                if !model.openScreenLink(destination, in: windowRoutes) {
                    model.message = "That is no longer on \(computerName(destination.device))."
                }
                return .handled
            }
            if let fileLink = FileLink.parse(url) {
                openRemoteFile(fileLink)
                return .handled
            }
            outer(url)
            return .handled
        })
        .sheet(item: $file) { SharedFileViewer(source: .shared($0, device)) }
        .sheet(item: $remoteFile) { RemoteFileLinkSheet(request: $0) }
    }

    private func openRemoteFile(_ link: FileLink) {
        guard let machine = model.fleet.machines.first(where: { $0.id == device }) else {
            model.message = "That computer is not paired with this phone."
            return
        }
        guard let home = machine.home else {
            model.message = "\(machine.computer.name) is not connected yet."
            return
        }
        let current = pane.flatMap { paneId in
            home.workspaces.first { ws in
                ws.chats.contains { $0.pane == paneId }
                    || ws.terminals.contains { $0.agent?.pane == paneId || $0.panes.contains { $0.pane == paneId } }
            }
        }
        guard let resolved = FileLink.resolve(link, currentWorkspace: current, workspaces: home.workspaces) else {
            model.message = "That file is outside \(machine.computer.name)’s open workspaces."
            return
        }
        guard let branch = resolved.workspace.branch, !branch.isEmpty else {
            model.message = "Files can only be opened on a workspace with an active branch."
            return
        }
        remoteFile = RemoteFileLinkRequest(
            key: WorkspaceKey(device: device, workspace: resolved.workspace.id),
            branch: branch,
            cwd: resolved.workspace.cwd,
            relativePath: resolved.relativePath,
            absolutePath: resolved.absolutePath,
            startLine: resolved.startLine,
            endLine: resolved.endLine
        )
    }

    private func computerName(_ device: String) -> String {
        model.fleet.machines.first { $0.id == device }?.computer.name ?? "your computer"
    }
}

extension ChatItem {
    var linkSelection: ScreenLink.ChatSelection {
        .init(pane: chat.pane, computer: computer, summary: chat.summary)
    }
}

extension Fleet {
    /// A list action must not open the transcript or mark this chat read.
    func chatReference(_ row: ScreenLink.ChatSelection) -> String? {
        guard let machine = machines.first(where: { $0.id == row.device }), machine.watching,
              !machine.stale, case .online = machine.status else { return nil }
        let current = machine.home?.workspaces.lazy.flatMap(\.chats).first { $0.pane == row.pane }
        return row.reference(on: machine.computer, current: current?.summary)
    }
}

/// Keep feedback on the surface that handled the action, including the session sheet.
struct ChatLinkFeedback: Identifiable {
    let id = UUID()
    let copied: Bool

    @MainActor
    static func copy(_ reference: String?) -> Self {
        guard let reference, !LockState.shared.hidesNames else { return Self(copied: false) }
        UIPasteboard.general.string = reference
        return Self(copied: true)
    }
}

extension View {
    func chatLinkFeedback(_ feedback: Binding<ChatLinkFeedback?>) -> some View {
        overlay(alignment: .top) {
            if let result = feedback.wrappedValue {
                ToastCapsule(
                    lead: result.copied ? .symbol("checkmark", Tokens.Status.done) : .symbol("exclamationmark.triangle", Tokens.Tone.attention),
                    title: result.copied ? "Chat link copied" : "Reconnect to copy this link",
                    compact: true
                )
                .accessibilityIdentifier(result.copied ? "chat-link-copied" : "chat-link-unavailable")
                .allowsHitTesting(false)
                .padding(.top, Tokens.Space.s)
                .task(id: result.id) {
                    try? await Task.sleep(for: .seconds(result.copied ? 2 : 4))
                    if !Task.isCancelled, feedback.wrappedValue?.id == result.id { feedback.wrappedValue = nil }
                }
            }
        }
    }
}
