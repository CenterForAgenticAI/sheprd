import Foundation

/// Both the + sheet and slash completion use the current chat's choices.
public struct ComposerChoice: Hashable, Sendable, Identifiable {
    public enum Tab: String, CaseIterable, Sendable {
        case commands = "Commands", shortcuts = "Shortcuts", skills = "Skills", suggestions = "Suggestions"
    }

    public let tab: Tab
    public let title: String
    public let detail: String
    public let insertion: String
    public var shortcut: TextShortcut?
    /// The agent's or the computer's suggestion a Suggestions row brings back.
    public var suggestion: NextStep.Suggestion?
    /// Whether the chat still offers `suggestion`, so a tap may act on it.
    public var current = false
    /// Whether acting on it runs a command in place of prompting the agent.
    public var runs = false
    public var id: String { tab.rawValue + ":" + (shortcut?.id ?? suggestion?.id ?? title) }
    public var opensSession: Bool { insertion.isEmpty }
    /// While a turn runs, the chat queues a command until it finishes.
    public var queuedDetail: String {
        detail.isEmpty ? "Queued until this turn finishes" : "Queued until this turn finishes · " + detail
    }

    public static func choices(commands: [SlashCommand], shortcuts: [TextShortcut],
                               session: Bool, model: Bool) -> [Self] {
        var seen = Set<String>()
        var rows: [Self] = []
        for command in commands where !command.name.isEmpty && seen.insert(command.name).inserted {
            let skill = command.name.hasPrefix("skill:")
            let title = skill ? String(command.name.dropFirst(6)) : "/" + command.name
            let detail = [command.hint, command.description].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
            rows.append(Self(tab: skill ? .skills : .commands, title: title, detail: detail, insertion: "/\(command.name) "))
        }
        if session {
            if model && !seen.contains("model") {
                rows.append(Self(tab: .commands, title: "/model", detail: "Change the model or reasoning effort", insertion: ""))
            }
            if !seen.contains("status") {
                rows.append(Self(tab: .commands, title: "/status", detail: "Check context and usage", insertion: ""))
            }
        }
        return rows + shortcuts.map {
            Self(tab: .shortcuts, title: $0.label, detail: $0.text, insertion: $0.text, shortcut: $0)
        }
    }

    /// What `transcript` offers now, dismissed or not, including what the
    /// card above the composer has no room for.
    public static func current(in transcript: Transcript, live: NextStep.Recommendations? = nil,
                               shortcuts: [TextShortcut]) -> NextStep.Offer? {
        NextStep.offer(in: transcript, live: live, shortcuts: shortcuts, limit: NextStep.maxHistory)
    }

    /// The + sheet's Suggestions: what `transcript` offers now, dismissed or
    /// not, then what its earlier replies suggested, `older` being the
    /// loaded entries right before it. Scans them all, so take it when the
    /// sheet opens.
    public static func suggestions(in transcript: Transcript, older: [Entry] = [], live: NextStep.Recommendations? = nil,
                                   shortcuts: [TextShortcut]) -> [Self] {
        let offer = current(in: transcript, live: live, shortcuts: shortcuts)
        let offered = offer?.suggestions(shortcuts: shortcuts) ?? []
        let texts = Set(offered.map(\.text))
        let earlier = NextStep.history(in: older + transcript.entries, except: offer?.entry, shortcuts: shortcuts)
            .filter { !texts.contains($0.suggestion.text) }
        func row(_ suggestion: NextStep.Suggestion, current: Bool, sent: Bool) -> Self {
            let words = suggestion.run ?? (suggestion.shortcut == nil ? nil : suggestion.text)
            return Self(tab: .suggestions, title: suggestion.label,
                        detail: [sent ? "Sent" : nil, words].compactMap { $0 }.joined(separator: " · "),
                        insertion: suggestion.text, suggestion: suggestion, current: current,
                        runs: suggestion.run != nil && transcript.runsCommands)
        }
        return (offered.map { row($0, current: true, sent: false) }
            + earlier.map { row($0.suggestion, current: false, sent: $0.sent) }).prefix(NextStep.maxHistory).map { $0 }
    }

    public static func slashQuery(_ draft: String) -> String? {
        guard draft.first == "/", !draft.dropFirst().contains(where: { $0.isWhitespace || $0 == "/" }) else { return nil }
        return String(draft.dropFirst())
    }

    public func matches(_ query: String, inline: Bool) -> Bool {
        query.isEmpty || title.localizedCaseInsensitiveContains(query)
            || (tab == .skills && query.contains(":") && insertion.localizedCaseInsensitiveContains(query))
            || (!inline && detail.localizedCaseInsensitiveContains(query))
    }

    /// A slash query counts as a draft, so completing one always leaves the text editable.
    /// An older suggestion may no longer apply, so it waits in the composer for review,
    /// as does one no longer among `offered`, what the chat offers at the tap.
    public func sendsImmediately(draft: String, hasAttachments: Bool, canSend: Bool,
                                 offered: [NextStep.Suggestion] = []) -> Bool {
        (shortcut != nil || current && suggestion.map(offered.contains) == true) && canSend && draft.isEmpty && !hasAttachments
    }

    /// Codex accepts these two commands only as the whole prompt.
    public func applying(to draft: String, agent: String, hasAttachments: Bool = false) -> String? {
        let query = Self.slashQuery(draft)
        if tab == .commands, agent.lowercased() == "codex", title == "/review" || title == "/compact" {
            guard !hasAttachments else { return nil }
            if draft.allSatisfy({ $0.isWhitespace }) { return insertion }
            guard let query, matches(query, inline: true) else { return nil }
        }
        // A suggestion never completes a slash query. Several combine one per
        // line, as the card above the composer does.
        if tab == .suggestions {
            return draft + (draft.isEmpty || draft.hasSuffix("\n") ? "" : "\n") + insertion
        }
        if query != nil { return insertion }
        if opensSession { return draft }
        if tab == .shortcuts {
            return draft + (draft.last?.isWhitespace == false ? " " : "") + insertion
        }
        return insertion + draft
    }

    /// Normalized agent key used to match cached chat commands across display names and ids.
    public static func agentCommandKey(_ agent: String?) -> String {
        let mark = AgentMark.named(agent)
        return mark == "generic"
            ? (agent ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            : mark
    }

    /// Drops workspace-scoped skills (`skill:*`) when reusing commands outside the same project.
    public static func withoutSkills(_ commands: [SlashCommand]) -> [SlashCommand] {
        commands.filter { !$0.name.hasPrefix("skill:") }
    }

    /// Splits `workspaces` into `(same, other)` for `folder` and optional `repository`.
    /// When no project is known yet, all workspaces stay in `other` so project-only skills
    /// are never offered blindly.
    public static func projectWorkspaces(
        _ workspaces: [Home.Workspace],
        folder: String?,
        repository: NewSources.Repository? = nil
    ) -> (same: [Home.Workspace], other: [Home.Workspace]) {
        let target = Self.normalizedPath(folder)
        guard !target.isEmpty || repository != nil else { return ([], workspaces) }
        let direct = target.isEmpty ? [] : workspaces.filter { Self.normalizedPath($0.cwd) == target }
        let worktreeKeys = Set(direct.compactMap { $0.worktree?.key })
        var repoKeys = Set<String>()
        if let repository {
            repoKeys.insert("\(repository.host.lowercased())/\(repository.owner.lowercased())/\(repository.repo.lowercased())")
        }
        for ws in direct {
            if let gh = ws.github {
                repoKeys.insert("\(gh.host.lowercased())/\(gh.owner.lowercased())/\(gh.repo.lowercased())")
            }
        }
        let same = workspaces.filter { ws in
            if !target.isEmpty && Self.normalizedPath(ws.cwd) == target { return true }
            if let key = ws.worktree?.key, worktreeKeys.contains(key) { return true }
            if let gh = ws.github,
               repoKeys.contains("\(gh.host.lowercased())/\(gh.owner.lowercased())/\(gh.repo.lowercased())") {
                return true
            }
            return false
        }
        let sameIDs = Set(same.map(\.id))
        return (same, workspaces.filter { !sameIDs.contains($0.id) })
    }

    private static func normalizedPath(_ path: String?) -> String {
        var value = (path ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        while value.count > 1 && value.hasSuffix("/") { value.removeLast() }
        return value
    }
}
