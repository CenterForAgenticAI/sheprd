import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite struct ComposerChoiceTests {
    @Test func aCommandSaysItWaitsForTheRunningTurn() {
        let rows = ComposerChoice.choices(
            commands: [SlashCommand(name: "review", description: "Look it over"), SlashCommand(name: "compact", description: "")],
            shortcuts: [], session: false, model: false
        )
        #expect(rows.map(\.queuedDetail) == ["Queued until this turn finishes · Look it over", "Queued until this turn finishes"])
    }

    @Test func onlyShortcutsSendIntoAnEmptyChatComposer() {
        let rows = ComposerChoice.choices(
            commands: [SlashCommand(name: "review", description: ""), SlashCommand(name: "skill:pdf", description: "")],
            shortcuts: [.proceed], session: true, model: true
        )
        let immediate = rows.filter { $0.sendsImmediately(draft: "", hasAttachments: false, canSend: true) }
        #expect(immediate.map(\.insertion) == [TextShortcut.proceed.text])
        for row in rows {
            #expect(!row.sendsImmediately(draft: "Keep", hasAttachments: false, canSend: true))
            #expect(!row.sendsImmediately(draft: "/pro", hasAttachments: false, canSend: true))
            #expect(!row.sendsImmediately(draft: "", hasAttachments: true, canSend: true))
            #expect(!row.sendsImmediately(draft: "", hasAttachments: false, canSend: false))
        }
    }

    private func chat(_ kinds: [EntryKind], runs: Bool = true) -> Transcript {
        var transcript = Transcript(agent: "Claude")
        transcript.status = .idle
        transcript.runsCommands = runs
        transcript.entries = kinds.enumerated().map { Entry(id: EntryId(UInt64($0.offset + 1)), kind: $0.element) }
        return transcript
    }

    @Test func suggestionsComeBackCurrentFirstThenNewestReply() {
        let transcript = chat([
            .agent(text: "One.\n::next Run the tests\n::next Commit"),
            .user(text: "Commit", files: 0),
            .agent(text: "```\n::next Not this\n```\n::next Open a PR"),
            .user(text: "Something else", files: 0),
            .agent(text: "Two.\n::next Merge it `$ gh pr merge 1`\n::next Run the tests\n::next shortcut:gone"),
        ])
        let live = NextStep.Recommendations(hints: [.init(key: "ci", label: "Fix CI", shortcut: nil)], passed: false)
        let rows = ComposerChoice.suggestions(in: transcript, live: live, shortcuts: [])
        #expect(rows.map(\.title) == ["Fix CI", "Merge it", "Run the tests", "Open a PR", "Commit"])
        #expect(rows.map(\.current) == [true, true, true, false, false])
        #expect(rows.map(\.detail) == ["", "gh pr merge 1", "", "", "Sent"])
        #expect(rows.map(\.runs) == [false, true, false, false, false])
        #expect(Set(rows.map(\.id)).count == rows.count)
    }

    @Test func onlyACurrentSuggestionSendsAndADraftIsKept() throws {
        var transcript = chat([
            .agent(text: "::next Old"), .user(text: "Hi", files: 0), .agent(text: "::next New"),
        ], runs: false)
        let rows = ComposerChoice.suggestions(in: transcript, shortcuts: [])
        let offered = rows.compactMap(\.suggestion)
        #expect(rows.map { $0.sendsImmediately(draft: "", hasAttachments: false, canSend: true, offered: offered) } == [true, false])
        let new = try #require(rows.first)
        #expect(!new.sendsImmediately(draft: "Keep", hasAttachments: false, canSend: true, offered: offered))
        // The chat moved on while the sheet was open.
        #expect(!new.sendsImmediately(draft: "", hasAttachments: false, canSend: true, offered: []))
        #expect(new.applying(to: "Keep", agent: "Claude") == "Keep\nNew")
        #expect(new.applying(to: "/review", agent: "Codex") == "/review\nNew")
        #expect(new.applying(to: "", agent: "Claude") == "New")
        // Older messages the person loaded count too, but never as current.
        let older = [Entry(id: 0, kind: .agent(text: "::next Oldest"))]
        let all = ComposerChoice.suggestions(in: transcript, older: older, shortcuts: [])
        #expect(all.map(\.title) == ["New", "Old", "Oldest"])
        #expect(all.map(\.current) == [true, false, false])
        // While a turn runs, the chat offers none, so all wait for review.
        transcript.status = .working
        #expect(ComposerChoice.suggestions(in: transcript, shortcuts: []).map(\.current) == [false, false])
    }

    @Test func whatTheCardHasNoRoomForIsStillCurrent() {
        let transcript = chat([.agent(text: "::next Merge PR #7 `$ gh pr merge 7`\n::next Test\n::next Ship\n::next Fourth")])
        let live = NextStep.Recommendations(hints: [
            .init(key: "ci", label: "Fix CI", shortcut: nil),
            .init(key: "merge", label: "Merge PR #7", shortcut: nil, run: "gh pr merge 7 --squash"),
        ], passed: false)
        #expect(NextStep.offer(in: transcript, live: live)?.texts.count == 3)
        // The agent's own merge repeats the live one, so it is in neither group.
        let rows = ComposerChoice.suggestions(in: transcript, live: live, shortcuts: [])
        #expect(rows.map(\.title) == ["Fix CI", "Merge PR #7", "Test", "Ship"])
        #expect(rows.map(\.current) == [true, true, true, true])
    }

    @Test func aShortcutSuggestedShowsItsLabelAndHistoryIsBounded() {
        let named = chat([.agent(text: "::next shortcut:\(TextShortcut.proceed.id)")])
        let row = ComposerChoice.suggestions(in: named, shortcuts: [.proceed]).first
        #expect(row?.title == TextShortcut.proceed.label)
        #expect(row?.insertion == TextShortcut.proceed.text)
        let long = chat((0..<150).map { .agent(text: "::next Step \($0)") })
        #expect(ComposerChoice.suggestions(in: long, shortcuts: []).count == 100)
    }

    @Test func standaloneCommandsKeepDraftsAndAttachments() throws {
        let commands = try JSONDecoder().decode([SlashCommand].self,
            from: Data(#"[{"name":"review"},{"name":"compact"}]"#.utf8))
        let rows = ComposerChoice.choices(commands: commands, shortcuts: [], session: false, model: false)
        #expect(rows.count == 2)
        for row in rows {
            #expect(row.applying(to: "Explain this", agent: "Codex") == nil)
            #expect(row.applying(to: "/tmp", agent: "codex") == nil)
            #expect(row.applying(to: "/", agent: "Codex", hasAttachments: true) == nil)
            #expect(row.applying(to: "", agent: "Codex") == row.insertion)
            #expect(row.applying(to: String(row.title.prefix(3)), agent: "codex") == row.insertion)
            #expect(row.applying(to: "Explain this", agent: "Claude") == row.insertion + "Explain this")
        }
    }

    @Test func choicesRespectAgentAndDraft() throws {
        let commands = try JSONDecoder().decode([SlashCommand].self,
            from: Data(#"[{"name":"review","hint":"target"},{"name":"skill:pdf","description":"Documents"},{"name":"review"},{"name":"model"}]"#.utf8))
        let rows = ComposerChoice.choices(commands: commands, shortcuts: [.proceed], session: true, model: true)
        #expect(rows.map(\.title) == ["/review", "pdf", "/model", "/status", TextShortcut.proceed.label])
        #expect(rows[0].applying(to: "/re", agent: "Claude") == "/review ")
        #expect(rows[1].matches("PDF", inline: true))
        #expect(rows[1].matches("skill:pd", inline: true))
        #expect(!rows[1].matches("s", inline: true))
        #expect(rows[3].applying(to: "/tmp/notes", agent: "Claude") == "/tmp/notes")
        #expect(rows[1].matches("document", inline: false))
        #expect(rows[1].applying(to: "Read this", agent: "Claude") == "/skill:pdf Read this")
        #expect(!rows[2].opensSession)
        #expect(rows[3].applying(to: "Keep", agent: "Claude") == "Keep")
        #expect(rows[4].applying(to: "/pro", agent: "Claude") == TextShortcut.proceed.text)
        #expect(rows[4].applying(to: "Keep", agent: "Claude") == "Keep " + TextShortcut.proceed.text)
        #expect(ComposerChoice.slashQuery("/") == "")
        #expect(ComposerChoice.slashQuery("/review file") == nil)
        #expect(ComposerChoice.slashQuery("path/to") == nil)
        #expect(ComposerChoice.choices(commands: [], shortcuts: [], session: false, model: false).isEmpty)
    }

    @Test func projectCommandScopeExcludesCrossProjectSkills() throws {
        let alphaMain = Home.Workspace(
            id: "a-main", label: "alpha", branch: nil, cwd: "/code/alpha",
            worktree: .init(key: "repo-a", label: "alpha", linked: false),
            pullRequest: nil, chats: [], terminals: [],
            github: .init(host: "github.com", owner: "org", repo: "alpha")
        )
        let alphaLinked = Home.Workspace(
            id: "a-wt", label: "alpha-wt", branch: nil, cwd: "/wt/alpha-1",
            worktree: .init(key: "repo-a", label: "alpha", linked: true),
            pullRequest: nil, chats: [], terminals: []
        )
        let beta = Home.Workspace(
            id: "b-main", label: "beta", branch: nil, cwd: "/code/beta",
            worktree: .init(key: "repo-b", label: "beta", linked: false),
            pullRequest: nil, chats: [], terminals: [],
            github: .init(host: "github.com", owner: "org", repo: "beta")
        )
        let all = [alphaMain, alphaLinked, beta]

        let byFolder = ComposerChoice.projectWorkspaces(all, folder: "/code/alpha/")
        #expect(byFolder.same.map(\.id) == ["a-main", "a-wt"])
        #expect(byFolder.other.map(\.id) == ["b-main"])

        let byRepo = ComposerChoice.projectWorkspaces(
            all, folder: "/other/path", repository: .init(host: "github.com", owner: "org", repo: "beta")
        )
        #expect(byRepo.same.map(\.id) == ["b-main"])
        #expect(byRepo.other.map(\.id) == ["a-main", "a-wt"])

        let unknown = ComposerChoice.projectWorkspaces(all, folder: nil)
        #expect(unknown.same.isEmpty)
        #expect(unknown.other.count == 3)

        let commands = try JSONDecoder().decode([SlashCommand].self,
            from: Data(#"[{"name":"review"},{"name":"skill:project-only"},{"name":"compact"}]"#.utf8))
        #expect(ComposerChoice.withoutSkills(commands).map(\.name) == ["review", "compact"])
        #expect(ComposerChoice.agentCommandKey("Antigravity") == "agy")
        #expect(ComposerChoice.agentCommandKey(nil) == "")
    }
}
