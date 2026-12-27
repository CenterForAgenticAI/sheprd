import Testing
@testable import SheprdRemoteCore

/// The project picker's Recent section.
struct RecentFoldersTests {
    private static func workspace(_ cwd: String, at ms: UInt64?, repository: String? = nil, linked: Bool = false) -> Home.Workspace {
        var summary = Home.Summary(connected: true, status: .idle, question: nil, questions: 0, lastText: nil, turnStartedMs: nil, usagePercent: nil)
        summary.lastTurnEndedMs = ms
        let chat = Home.ChatRow(pane: cwd, tab: cwd, title: "", agent: nil, status: .idle, summary: summary)
        let tree = repository.map { Home.Worktree(key: "/code/\($0)/.git", label: $0, linked: linked) }
        return Home.Workspace(id: cwd, label: cwd, branch: nil, cwd: cwd, worktree: tree, pullRequest: nil, chats: [chat], terminals: [])
    }

    private static func recent(_ workspaces: [Home.Workspace], roots: [String] = [], made: RecentWorkspace? = nil, own: RecentWorkspace? = nil) -> [String] {
        var home = Home(computer: "c", fingerprint: "f", connected: true, waiting: 0, workspaces: workspaces)
        home.recentWorkspace = made
        let options = NewOptions(agents: [], recent: workspaces.map(\.cwd), roots: [.init(path: "/code", folders: roots)])
        return home.recentFolders(options: options, made: own)
    }

    @Test func theLastWorkedInComesFirstAndTheUnknownIsLeftOut() {
        #expect(Self.recent([
            Self.workspace("/code/a", at: 1), Self.workspace("/code/b", at: 3), Self.workspace("/code/c", at: nil),
        ]) == ["/code/b", "/code/a"])
    }

    @Test func worktreesCountForTheirRepositoryOnce() {
        #expect(Self.recent([
            Self.workspace("/code/web", at: 5),
            Self.workspace("/wt/one", at: 9, repository: "api", linked: true),
            Self.workspace("/wt/two", at: 2, repository: "api", linked: true),
        ], roots: ["/code/api"]) == ["/code/api", "/code/web"])
    }

    @Test func aWorktreeOfARepositoryNotOfferedIsLeftOut() {
        #expect(Self.recent([Self.workspace("/wt/one", at: 9, repository: "api", linked: true)]).isEmpty)
    }

    @Test func anotherRepositoryOfTheSameNameIsNotCredited() {
        var worktree = Self.workspace("/wt/one", at: 9, repository: "api", linked: true)
        worktree.worktree?.key = "/old/api/.git"
        #expect(Self.recent([worktree], roots: ["/code/api"]).isEmpty)
    }

    @Test func thePhonesOwnLastWorkspaceCountsWhenTheComputerTellsNone() {
        let own = RecentWorkspace(folder: "/code/api", project: "api", start: "folder", opens: "chat", agent: "claude", updatedMs: 7)
        #expect(Self.recent([Self.workspace("/code/web", at: 5)], roots: ["/code/api"], own: own) == ["/code/api", "/code/web"])
    }

    @Test func onlyTheLaterSavedWorkspaceCounts() {
        func saved(_ folder: String, at ms: UInt64) -> RecentWorkspace {
            RecentWorkspace(folder: folder, project: "", start: "folder", opens: "chat", agent: "claude", updatedMs: ms)
        }
        let roots = ["/code/a", "/code/b"]
        #expect(Self.recent([], roots: roots, made: saved("/code/b", at: 9), own: saved("/code/a", at: 7)) == ["/code/b"])
        #expect(Self.recent([], roots: roots, made: saved("/code/b", at: 7), own: saved("/code/a", at: 9)) == ["/code/a"])
    }

    @Test func theLastWorkspaceMadeCounts() {
        let made = RecentWorkspace(folder: "/code/api", project: "api", start: "folder", opens: "chat", agent: "claude", updatedMs: 7)
        #expect(Self.recent([Self.workspace("/code/web", at: 5)], roots: ["/code/api"], made: made) == ["/code/api", "/code/web"])
    }

    @Test func onlyAFewAreListed() {
        let many = (1...9).map { Self.workspace("/code/\($0)", at: UInt64($0)) }
        #expect(Self.recent(many) == ["/code/9", "/code/8", "/code/7", "/code/6", "/code/5"])
    }
}
