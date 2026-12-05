import Foundation
import SheprdRemoteCore

/// A new workspace its computer is making in the background
/// (`POST /api/v2/creations`): the form closes as soon as the computer
/// accepts it, and `CreationToast` follows each step until it opens.
struct PendingCreation: Identifiable, Equatable {
    enum Outcome: Equatable {
        /// Made, but the person moved on meanwhile: it waits for a tap.
        case ready(Created)
        case failed(String)
    }

    let id = UUID()
    let device: String
    /// The computer's id for it.
    let remote: String
    let request: NewWorkspaceRequest
    /// The tab the chat or terminal opens as.
    let tabTitle: String
    /// What the toast calls it: the workspace's name, else its branch or
    /// folder.
    let name: String
    let started: Date
    /// What was on screen when the form closed: the workspace opens by
    /// itself only while that still shows.
    let front: AgentControl.Front
    var step: CreationStep
    /// The computer has not answered the last few checks.
    var waiting = false
    var outcome: Outcome?
}

extension AppModel {
    /// How often a creation is checked on.
    static let creationPoll: Duration = .milliseconds(500)
    /// Checks in a row that may go unanswered before the toast gives up.
    static let creationMisses = 120
    /// How long a made workspace the person moved away from stays offered.
    static let creationReadyFor: Duration = .seconds(30)

    /// Asks `device` to make `request` in the background. False when the
    /// computer is too old to, and the caller waits for it instead.
    func startCreation(_ request: NewWorkspaceRequest, device: String, tabTitle: String) async throws -> Bool {
        let accepted: CreationAccepted
        do {
            accepted = try await fleet.call(device) { client, token in
                try await client.startCreation(request, bearer: token)
            }
        } catch RemoteError.status(404, _) {
            return false
        }
        let candidates: [String?] = [request.title, request.branch, URL(fileURLWithPath: request.cwd).lastPathComponent]
        let named = candidates
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .first { !$0.isEmpty } ?? "workspace"
        let item = PendingCreation(
            device: device, remote: accepted.id, request: request, tabTitle: tabTitle,
            name: named, started: .now, front: agents.front, step: accepted.step
        )
        creations.append(item)
        Task { await follow(item.id) }
        return true
    }

    /// Opens a made workspace, or tries a failed one again.
    func act(on id: PendingCreation.ID) {
        guard let item = creations.first(where: { $0.id == id }) else { return }
        switch item.outcome {
        case let .ready(created):
            dismissCreation(id)
            open(created, of: item)
        case .failed:
            dismissCreation(id)
            Task {
                do {
                    if try await !startCreation(item.request, device: item.device, tabTitle: item.tabTitle) {
                        notice = "This computer's Sheprd is too old to create workspaces in the background. Update it, or create the workspace again."
                    }
                } catch {
                    notice = error.localizedDescription
                }
            }
        case nil:
            break
        }
    }

    func dismissCreation(_ id: PendingCreation.ID) {
        creations.removeAll { $0.id == id }
    }

    private func follow(_ id: PendingCreation.ID) async {
        var misses = 0
        while let item = creations.first(where: { $0.id == id }), item.outcome == nil {
            try? await Task.sleep(for: Self.creationPoll)
            let status: CreationStatus
            do {
                status = try await fleet.call(item.device) { client, token in
                    try await client.creation(item.remote, bearer: token)
                }
                misses = 0
            } catch RemoteError.status(404, _) {
                update(id) {
                    $0.outcome = .failed("The computer lost track of this workspace, perhaps by restarting. Look for it in Workspaces.")
                }
                return
            } catch {
                misses += 1
                let lost = misses >= Self.creationMisses
                update(id) {
                    $0.waiting = true
                    if lost { $0.outcome = .failed("The computer stopped answering. Look for the workspace in Workspaces once it is back.") }
                }
                if lost { return }
                continue
            }
            if status.step == .done, let created = status.created {
                finish(id, created)
                return
            }
            switch status.step {
            case .done, .failed:
                update(id) { $0.outcome = .failed(status.error ?? "The workspace could not be created.") }
                return
            default:
                update(id) {
                    $0.step = status.step
                    $0.waiting = false
                }
            }
        }
    }

    private func update(_ id: PendingCreation.ID, _ change: (inout PendingCreation) -> Void) {
        guard let index = creations.firstIndex(where: { $0.id == id }) else { return }
        change(&creations[index])
    }

    /// Opens it at once when the person is still where they asked from;
    /// otherwise the toast offers it for a while.
    private func finish(_ id: PendingCreation.ID, _ created: Created) {
        guard let item = creations.first(where: { $0.id == id }) else { return }
        if agents.front == item.front {
            dismissCreation(id)
            open(created, of: item)
            return
        }
        update(id) { $0.outcome = .ready(created) }
        Task {
            try? await Task.sleep(for: Self.creationReadyFor)
            dismissCreation(id)
        }
    }

    private func open(_ created: Created, of item: PendingCreation) {
        if item.request.opens == .shell {
            if let pane = created.pane {
                pendingRoute = .term(PaneKey(device: item.device, pane: pane), title: item.request.title ?? item.tabTitle)
            }
            return
        }
        recentAgent = item.request.agent
        opened(created, prompt: item.request.prompt, start: item.request.start, device: item.device, title: item.tabTitle)
    }
}
