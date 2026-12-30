import Foundation
import SheprdRemoteCore

/// A made-up fleet for someone with no computer paired yet, such as App
/// Review: two computers, their workspaces, chats with a question waiting,
/// and a terminal (`DemoData`). Nothing in it reaches a network. `Fleet`
/// shows these homes as if the computers had sent them, starts no link for
/// them, and answers every call to them with `FleetError.demo`; pairing a
/// real computer ends it.
enum DemoFleet {
    static let computers = DemoData.computers

    static func owns(_ device: String) -> Bool { DemoData.owns(device) }

    /// The machines `Fleet` shows while the demo runs.
    static func machines(now: Date = .now) -> [Fleet.Machine] {
        computers.map { computer in
            Fleet.Machine(computer: computer, status: status(of: computer),
                          home: scaled(DemoData.home(of: computer.device, now: now)), stale: false, updated: now, watching: true)
        }
    }

    /// Online, or, with `-demoUnpaired YES`, unpaired for the last
    /// computer, to show what the avatar's exclamation mark leads to.
    private static func status(of computer: Computer) -> LinkStatus {
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "demoUnpaired"), computer.device == computers.last?.device {
            return .revoked
        }
        #endif
        return .online(origin: DemoData.origin)
    }

    /// `-demoScale N` repeats each computer's workspaces N times, so Home
    /// lists as many agents as a busy fleet does (`HomeBench`).
    private static func scaled(_ home: Home?) -> Home? {
        #if DEBUG
        let times = UserDefaults.standard.integer(forKey: "demoScale")
        guard times > 1, var home else { return home }
        let workspaces = home.workspaces
        home.workspaces = (0..<times).flatMap { copy in
            workspaces.map { workspace in
                guard copy > 0 else { return workspace }
                var workspace = workspace
                workspace.id += "-\(copy)"
                workspace.label += " \(copy)"
                workspace.chats = workspace.chats.map { chat in
                    var chat = chat
                    chat.pane += "-\(copy)"
                    return chat
                }
                workspace.terminals = workspace.terminals.map { terminal in
                    var terminal = terminal
                    terminal.tab += "-\(copy)"
                    return terminal
                }
                return workspace
            }
        }
        return home
        #else
        return home
        #endif
    }

    /// Opening a chat reads its reply in the in-memory demo, just as a
    /// paired computer reports it read in the next home it sends.
    static func markOpened(_ key: PaneKey, in machines: inout [Fleet.Machine]) {
        guard let machine = machines.firstIndex(where: { $0.id == key.device }),
              var home = machines[machine].home else { return }
        for workspace in home.workspaces.indices {
            if let chat = home.workspaces[workspace].chats.firstIndex(where: { $0.pane == key.pane && $0.unread == true }) {
                home.workspaces[workspace].chats[chat].unread = false
                machines[machine].home = home
                return
            }
        }
    }

    /// Stars or unstars an agent in the in-memory demo, just as a paired
    /// computer reports it in the next home it sends.
    static func setFavorite(_ favorite: Bool, for key: PaneKey, in machines: inout [Fleet.Machine]) {
        guard let machine = machines.firstIndex(where: { $0.id == key.device }),
              var home = machines[machine].home else { return }
        for workspace in home.workspaces.indices {
            if let chat = home.workspaces[workspace].chats.firstIndex(where: { $0.pane == key.pane }) {
                home.workspaces[workspace].chats[chat].favorite = favorite
                machines[machine].home = home
                return
            }
            if let terminal = home.workspaces[workspace].terminals.firstIndex(where: { $0.agent(in: key.pane) != nil }) {
                var tab = home.workspaces[workspace].terminals[terminal]
                if tab.agent?.pane == key.pane {
                    tab.agent?.favorite = favorite
                } else if let pane = tab.panes.firstIndex(where: { $0.pane == key.pane }) {
                    tab.panes[pane].agent?.favorite = favorite
                }
                home.workspaces[workspace].terminals[terminal] = tab
                machines[machine].home = home
                return
            }
        }
    }

    /// What a demo chat shows when opened; nil for any other chat. The
    /// longer ones are the simulator loop's samples.
    static func transcript(_ key: PaneKey, now: Date = .now) -> Transcript? {
        guard owns(key.device) else { return nil }
        return switch key.pane {
        case "c1": .sample
        case "c4": .activitySample
        default: DemoData.transcript(pane: key.pane, now: now)
        }
    }

    /// What a demo terminal shows; nil for any other terminal.
    static func screen(_ key: PaneKey) -> TermScreen? {
        owns(key.device) ? DemoData.screen(pane: key.pane) : nil
    }

    /// Managed ACP coding agents shown on a demo computer's page.
    static func managedAgents(for device: String) -> ManagedAgentsStatus? {
        guard owns(device) else { return nil }
        return ManagedAgentsStatus(agents: [
            ManagedAgent(
                id: "claude",
                name: "Claude",
                installed: true,
                installable: true,
                authenticated: true,
                authMethods: [
                    AuthOption(id: "oauth", name: "Sign in with Claude", description: "Opens Claude sign-in in your browser.", kind: .oauth),
                    AuthOption(id: "api_key", name: "Use Anthropic API Key", description: "Saves ANTHROPIC_API_KEY securely on this computer.", kind: .apiKey),
                ]
            ),
            ManagedAgent(
                id: "codex",
                name: "Codex",
                installed: true,
                installable: true,
                authenticated: true,
                authMethods: [
                    AuthOption(id: "device_auth", name: "Sign in with ChatGPT (Device Code)", description: "Shows a short code to approve in your browser.", kind: .deviceCode),
                    AuthOption(id: "api_key", name: "Use OpenAI API Key", description: "Saves OPENAI_API_KEY securely on this computer.", kind: .apiKey),
                ]
            ),
            ManagedAgent(
                id: "gemini",
                name: "Gemini",
                installed: true,
                installable: true,
                authenticated: false,
                authMethods: [
                    AuthOption(id: "oauth", name: "Sign in with Google", description: "Opens Google sign-in and accepts the auth code.", kind: .oauth),
                    AuthOption(id: "api_key", name: "Use Gemini API Key", description: "Saves GEMINI_API_KEY securely on this computer.", kind: .apiKey),
                ]
            ),
            ManagedAgent(id: "copilot", name: "GitHub Copilot", installed: false, installable: true, authenticated: false),
            ManagedAgent(id: "opencode", name: "OpenCode", installed: false, installable: true, authenticated: false),
            ManagedAgent(id: "kimi", name: "Kimi", installed: false, installable: true, authenticated: false),
            ManagedAgent(id: "pi", name: "Pi", installed: false, installable: true, authenticated: false),
        ])
    }
}
