import Foundation
import Observation
import SheprdRemoteCore

/// The asking of an agent to look for what a search missed: whether it is
/// on its way to a computer, and why the last one did not go.
@MainActor
@Observable
final class AskAgent {
    fileprivate(set) var sending = false
    fileprivate(set) var problem: (query: String, text: String)?
}

extension AppModel {
    /// The computer an agent asked now would run on; nil when none is
    /// connected.
    private var findComputer: String? {
        AgentFind.computer(
            filteredTo: tagFilter.shown(among: shownComputers), last: recentWorkspace?.device,
            connected: fleet.machines.filter { if case .online = $0.status { true } else { false } }.map(\.id)
        )
    }

    /// Whether an agent can be asked to find `query`, or is being.
    func canAskAgent(toFind query: String) -> Bool {
        AgentFind.canFind(query) && (askingAgent || findComputer != nil)
    }

    /// One is being started, so another cannot be.
    var askingAgent: Bool {
        asking.sending || creations.contains { $0.request.find != nil && $0.outcome == nil }
    }

    /// Why the agent asked to find `query` did not start.
    func askAgentProblem(_ query: String) -> String? {
        if let problem = asking.problem, problem.query == query { return problem.text }
        let prompt = AgentFind.prompt(for: query)
        let asked = creations.last { $0.request.find != nil && $0.request.prompt == prompt }
        if case let .failed(text) = asked?.outcome { return text }
        return nil
    }

    /// Starts a temporary chat that looks for `query`, with the agent and
    /// the start the New Workspace form would open with. It opens once it
    /// is made, unless the person has moved on meanwhile.
    func askAgent(toFind query: String) {
        guard !askingAgent, let device = findComputer else { return }
        asking.sending = true
        asking.problem = nil
        // The failed one this replaces.
        for item in creations where item.request.find != nil {
            if case .failed = item.outcome { dismissCreation(item.id) }
        }
        let moves = navigations
        Task {
            defer { asking.sending = false }
            do {
                asking.problem = try await startFinding(query, on: device, moves: moves).map { (query, $0) }
            } catch {
                asking.problem = (query, error.localizedDescription)
            }
        }
    }

    /// Returns why `device` cannot, if it cannot.
    private func startFinding(_ query: String, on device: String, moves: Int) async throws -> String? {
        let options = try await fleet.newOptions(device)
        let name = shownComputers.displayName(forDevice: device) ?? "This computer"
        guard let home = options.home else {
            return "\(name) runs an older Sheprd that cannot start a chat outside a project. Update it from the computer’s page in Settings."
        }
        guard let choice = options.agent(preferring: [recentWorkspace?.workspace.agent, recentAgent, "claude"]) else {
            return "\(name) has no agent to ask."
        }
        let request = AgentFind.request(
            for: query, home: home, agent: choice.id, start: startChoice(for: choice.name).start, places: findPlaces()
        )
        if try await startCreation(request, device: device, tabTitle: choice.name, moves: moves) { return nil }
        // Too old to make it in the background: waited for here.
        let created = try await fleet.call(device) { client, token in
            try await client.createWorkspace(request, bearer: token)
        }
        recentAgent = choice.id
        if navigations == moves {
            opened(created, prompt: request.prompt, start: request.start, device: device, title: choice.name)
        } else {
            settle(created, prompt: request.prompt, start: request.start, device: device)
        }
        return nil
    }

    /// Every chat and terminal agent on every paired computer in Home's
    /// priority order, then the workspaces with neither.
    private func findPlaces() -> [AgentFind.Place] {
        let direct = GitHubDirect.shared
        let listed = (direct.lists.lists?.mine ?? []) + (direct.lists.lists?.reviewRequested ?? [])
        func place(
            _ title: String = "", in workspace: Home.Workspace, on computer: Computer,
            status: Home.AgentStatus, screen: AgentFind.Place.Screen
        ) -> AgentFind.Place {
            let pull = direct.badge(for: workspace)
            let titled = pull.flatMap { pull in
                listed.first { $0.number == pull.number && $0.url?.absoluteString.lowercased() == pull.url.lowercased() }
            }
            return AgentFind.Place(
                title: title, space: workspace.label, branch: workspace.branch, pullRequest: pull?.number,
                pullRequestTitle: titled?.title, computer: displayName(computer), status: status, screen: screen,
                on: computer.fingerprint
            )
        }
        let rows = HomeRow.sections(.priority, chats: fleet.chatItems, agents: fleet.agentTerminals).flatMap(\.items)
        let agents = rows.compactMap { row -> AgentFind.Place? in
            switch row {
            case let .chat(item):
                return place(item.chat.title, in: item.workspace, on: item.computer, status: row.status, screen: .chat(pane: item.chat.pane))
            case let .agent(item):
                guard let pane = item.terminal.agentPane?.pane else { return nil }
                return place(item.title, in: item.workspace, on: item.computer, status: row.status, screen: .term(pane: pane))
            }
        }
        let others = fleet.machines.flatMap { machine in
            (machine.home?.workspaces ?? [])
                .filter { $0.chats.isEmpty && $0.terminals.allSatisfy { $0.agent == nil } }
                .map { place(in: $0, on: machine.computer, status: .unknown, screen: .workspace($0.id)) }
        }
        return agents + others
    }
}
