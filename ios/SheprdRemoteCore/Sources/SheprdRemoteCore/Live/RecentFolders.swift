import Foundation

extension Home {
    /// How many folders the project picker's Recent section lists.
    public static let recentFolderLimit = 5

    /// The projects last worked in, the latest first: by their chats' and
    /// terminals' last activity, and the last workspace made here: the
    /// later of the computer's and `made`, the phone's own, as a computer
    /// too old tells of none. A linked
    /// worktree counts for its repository's own checkout. Only folders
    /// `options` offers are listed.
    public func recentFolders(options: NewOptions, made: RecentWorkspace? = nil, limit: Int = recentFolderLimit) -> [String] {
        let offered = options.folders
        var latest: [String: UInt64] = [:]
        func note(_ folder: String?, at ms: UInt64) {
            guard ms > 0, let folder, offered.contains(folder) else { return }
            latest[folder] = max(latest[folder] ?? 0, ms)
        }
        for workspace in workspaces {
            note(projectFolder(of: workspace, offered: offered), at: workspace.lastActivityMs)
        }
        if let made = [recentWorkspace, made].compactMap(\.self).max(by: { $0.updatedMs < $1.updatedMs }) {
            let workspace = workspaces.first { $0.cwd == made.folder }
            note(workspace.map { projectFolder(of: $0, offered: offered) } ?? made.folder, at: made.updatedMs)
        }
        return latest
            .sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
            .prefix(limit)
            .map(\.key)
    }

    /// The workspace's folder, or for a linked worktree its repository's
    /// own checkout; nil when that is not offered.
    private func projectFolder(of workspace: Workspace, offered: [String]) -> String? {
        guard let tree = workspace.worktree, tree.linked else { return workspace.cwd }
        if let own = workspaces.first(where: { $0.worktree?.key == tree.key && $0.worktree?.linked == false }) {
            return own.cwd
        }
        // The key is the repository's Git folder. Another repository may
        // share its name, so the name alone never matches.
        guard tree.key.hasSuffix("/.git") else { return nil }
        let checkout = String(tree.key.dropLast("/.git".count))
        return offered.contains(checkout) ? checkout : nil
    }
}

extension Home.Workspace {
    /// When a chat or terminal agent in it last did something, in
    /// milliseconds since the Unix epoch; 0 when unknown.
    var lastActivityMs: UInt64 {
        var latest: UInt64 = 0
        for chat in chats {
            latest = max(latest, chat.summary?.turnStartedMs ?? 0, chat.summary?.lastTurnEndedMs ?? 0)
        }
        for terminal in terminals {
            latest = max(latest, terminal.agent?.changedMs ?? 0)
            for pane in terminal.panes {
                latest = max(latest, pane.agent?.changedMs ?? 0)
            }
        }
        return latest
    }
}
