import Foundation
import Observation
import SheprdRemoteCore

/// Quick questions asked from the bar above a phone's tabs.
@MainActor
@Observable
final class QuickAsk {
    /// What is typed and not yet asked, kept while the composer is closed.
    var draft = ""
    /// The chats that answer one asked on this phone since it opened: only
    /// their answers open a screen by themselves.
    @ObservationIgnored fileprivate(set) var chats: Set<PaneKey> = []
    /// The last answer of each whose link was followed, so coming back to
    /// the chat does not open it again.
    @ObservationIgnored fileprivate var followed: [PaneKey: EntryId] = [:]
}

extension AppModel {
    /// Asks `question` on `device`: in `project` as a new worktree, else as
    /// a temporary chat in none. It opens once it is made, unless the person
    /// has moved on meanwhile. Returns why the computer cannot, if it cannot.
    func ask(
        _ question: String, on device: String, options: NewOptions, agent choice: AgentChoice, project: AskQuestion.Project?
    ) async throws -> String? {
        let request = AskQuestion.request(
            question, options: options, agent: choice.id, start: startChoice(for: choice.name).start, project: project,
            branch: NewWorkspaceRequest.proposedBranch(), places: findPlaces()
        )
        guard let request else { return tooOldForNoProject(device) }
        try await startAsked(request, on: device, title: choice.name, moves: navigations)
        return nil
    }

    /// Notes that `created` answers a quick question, when `request` was one.
    func noteAsked(_ created: Created, of request: NewWorkspaceRequest, device: String) {
        guard request.find?.ask == true, let pane = created.pane else { return }
        quick.chats.insert(PaneKey(device: device, pane: pane))
    }

    /// Opens what the quick question's chat `key`, now on screen, found,
    /// when its whole answer is one link: once for each answer, and not
    /// over a message being typed. The person asked for it, so it needs no
    /// "Let agents open screens"; like a tapped link, it only shows a
    /// screen this phone lists.
    func followAnswer(in transcript: Transcript, of key: PaneKey) {
        guard quick.chats.contains(key), transcript.draft?.text.isEmpty != false,
              let (entry, url) = AskQuestion.answer(in: transcript), quick.followed[key] != entry
        else { return }
        quick.followed[key] = entry
        guard let screen = ScreenLink.screen(url),
              let device = ScreenLink.device(url, own: key.device, among: fleet.machines.map(\.computer))
        else { return }
        // One that is gone by now leaves its link to say so when tapped.
        _ = agents.open(screen, on: device, model: self)
    }
}
