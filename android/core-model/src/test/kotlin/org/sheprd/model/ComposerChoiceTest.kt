package org.sheprd.model

import org.junit.Assert.*
import org.junit.Test

class ComposerChoiceTest {
    @Test fun aCommandSaysItWaitsForTheRunningTurn() {
        val rows = ComposerChoice.choices(
            listOf(SlashCommand("review", "Look it over"), SlashCommand("compact")), emptyList(), session = false, model = false,
        )
        assertEquals(
            listOf("Queued until this turn finishes · Look it over", "Queued until this turn finishes"),
            rows.map { it.queuedDetail },
        )
    }

    @Test fun onlyShortcutsSendIntoAnEmptyChatComposer() {
        val rows = ComposerChoice.choices(
            listOf(SlashCommand("review"), SlashCommand("skill:pdf")),
            listOf(TextShortcut("a", "Ship", "Commit it")), session = true, model = true,
        )
        assertEquals("Commit it", rows.single { it.sendsImmediately("", hasAttachments = false, canSend = true) }.insertion)
        for (row in rows) {
            assertFalse(row.sendsImmediately("Keep", hasAttachments = false, canSend = true))
            assertFalse(row.sendsImmediately("/sh", hasAttachments = false, canSend = true))
            assertFalse(row.sendsImmediately("", hasAttachments = true, canSend = true))
            assertFalse(row.sendsImmediately("", hasAttachments = false, canSend = false))
        }
    }

    private fun chat(vararg kinds: EntryKind, runs: Boolean = true) = Transcript(
        agent = "Claude", status = TranscriptStatus.Idle, runsCommands = runs,
        entries = kinds.mapIndexed { index, kind -> Entry(index + 1L, kind) },
    )

    @Test fun suggestionsComeBackCurrentFirstThenNewestReply() {
        val transcript = chat(
            EntryKind.Agent("One.\n::next Run the tests\n::next Commit"),
            EntryKind.User("Commit"),
            EntryKind.Agent("```\n::next Not this\n```\n::next Open a PR"),
            EntryKind.User("Something else"),
            EntryKind.Agent("Two.\n::next Merge it `$ gh pr merge 1`\n::next Run the tests\n::next shortcut:gone"),
        )
        val live = Recommendations(listOf(Recommendations.Hint("ci", "Fix CI")), passed = false)
        val rows = ComposerChoice.suggestions(transcript, live, TextShortcuts(emptyList()))
        assertEquals(listOf("Fix CI", "Merge it", "Run the tests", "Open a PR", "Commit"), rows.map { it.title })
        assertEquals(listOf(true, true, true, false, false), rows.map { it.current })
        assertEquals(listOf("", "gh pr merge 1", "", "", "Sent"), rows.map { it.detail })
        assertEquals(listOf(false, true, false, false, false), rows.map { it.runs })
        for (entry in transcript.entries) {
            val text = (entry.kind as? EntryKind.Agent)?.text ?: continue
            assertEquals(AgentMessage.parse(text).nextSteps, NextStep.steps(text))
        }
    }

    @Test fun onlyACurrentSuggestionSendsAndADraftIsKept() {
        val transcript = chat(EntryKind.Agent("::next Old"), EntryKind.User("Hi"), EntryKind.Agent("::next New"), runs = false)
        val rows = ComposerChoice.suggestions(transcript, null, TextShortcuts(emptyList()))
        val offered = rows.mapNotNull { it.suggestion }
        assertEquals(listOf(true, false), rows.map { it.sendsImmediately("", hasAttachments = false, canSend = true, offered = offered) })
        assertFalse(rows[0].sendsImmediately("Keep", hasAttachments = false, canSend = true, offered = offered))
        // The chat moved on while the sheet was open.
        assertFalse(rows[0].sendsImmediately("", hasAttachments = false, canSend = true, offered = emptyList()))
        assertEquals("Keep\nNew", rows[0].applyingTo("Keep", "Claude"))
        assertEquals("/review\nNew", rows[0].applyingTo("/review", "Codex"))
        assertEquals("New", rows[0].applyingTo("", "Claude"))
        // Older messages the person loaded count too, but never as current.
        val older = listOf(Entry(0, EntryKind.Agent("::next Oldest")))
        val all = ComposerChoice.suggestions(transcript, null, TextShortcuts(emptyList()), older)
        assertEquals(listOf("New", "Old", "Oldest"), all.map { it.title })
        assertEquals(listOf(true, false, false), all.map { it.current })
        // While a turn runs, the chat offers none, so all wait for review.
        val working = ComposerChoice.suggestions(transcript.copy(status = TranscriptStatus.Working), null, TextShortcuts(emptyList()))
        assertEquals(listOf(false, false), working.map { it.current })
        val long = chat(*Array(150) { EntryKind.Agent("::next Step $it") })
        assertEquals(100, ComposerChoice.suggestions(long, null, TextShortcuts(emptyList())).size)
    }

    @Test fun whatTheCardHasNoRoomForIsStillCurrent() {
        val transcript = chat(EntryKind.Agent("::next Merge PR #7 `$ gh pr merge 7`\n::next Test\n::next Ship\n::next Fourth"))
        val live = Recommendations(
            listOf(
                Recommendations.Hint("ci", "Fix CI"),
                Recommendations.Hint("merge", "Merge PR #7", run = "gh pr merge 7 --squash"),
            ),
            passed = false,
        )
        assertEquals(3, NextStep.shown(transcript, composerEmpty = true, live = live)?.suggestions?.size)
        // The agent's own merge repeats the live one, so it is in neither group.
        val rows = ComposerChoice.suggestions(transcript, live, TextShortcuts(emptyList()))
        assertEquals(listOf("Fix CI", "Merge PR #7", "Test", "Ship"), rows.map { it.title })
        assertTrue(rows.all { it.current })
    }

    @Test fun standaloneCommandsKeepDraftsAndAttachments() {
        val rows = ComposerChoice.choices(listOf(SlashCommand("review"), SlashCommand("compact")), emptyList(), false, false)
        assertEquals(2, rows.size)
        for (row in rows) {
            assertNull(row.applyingTo("Explain this", "Codex"))
            assertNull(row.applyingTo("/tmp", "codex"))
            assertNull(row.applyingTo("/", "Codex", hasAttachments = true))
            assertEquals(row.insertion, row.applyingTo("", "Codex"))
            assertEquals(row.insertion, row.applyingTo(row.title.take(3), "codex"))
            assertEquals(row.insertion + "Explain this", row.applyingTo("Explain this", "Claude"))
        }
    }

    @Test fun choicesRespectAgentAndDraft() {
        val rows = ComposerChoice.choices(
            listOf(SlashCommand("review"), SlashCommand("skill:pdf", "Documents"), SlashCommand("review"), SlashCommand("model")),
            listOf(TextShortcut("a", "Ship", "Commit it")), session = true, model = true,
        )
        assertEquals(listOf("/review", "pdf", "/model", "/status", "Ship"), rows.map { it.title })
        assertEquals("/review ", rows[0].applyingTo("/re", "Claude"))
        assertTrue(rows[1].matches("PDF", inline = true))
        assertTrue(rows[1].matches("skill:pd", inline = true))
        assertFalse(rows[1].matches("s", inline = true))
        assertEquals("/tmp/notes", rows[3].applyingTo("/tmp/notes", "Claude"))
        assertTrue(rows[1].matches("document", inline = false))
        assertEquals("/skill:pdf Read this", rows[1].applyingTo("Read this", "Claude"))
        assertFalse(rows[2].opensSession)
        assertEquals("Keep", rows[3].applyingTo("Keep", "Claude"))
        assertEquals("Commit it", rows[4].applyingTo("/sh", "Claude"))
        assertEquals("Keep Commit it", rows[4].applyingTo("Keep", "Claude"))
        assertEquals("", ComposerChoice.slashQuery("/"))
        assertNull(ComposerChoice.slashQuery("/review file"))
        assertNull(ComposerChoice.slashQuery("path/to"))
        assertTrue(ComposerChoice.choices(emptyList(), emptyList(), false, false).isEmpty())
    }

    @Test fun projectCommandScopeExcludesCrossProjectSkills() {
        val alphaMain = Home.Workspace(
            id = "a-main", label = "alpha", cwd = "/code/alpha",
            worktree = Home.Worktree(key = "repo-a", label = "alpha", linked = false),
            github = Home.GitHubRepository(host = "github.com", owner = "org", name = "alpha"),
        )
        val alphaLinked = Home.Workspace(
            id = "a-wt", label = "alpha-wt", cwd = "/wt/alpha-1",
            worktree = Home.Worktree(key = "repo-a", label = "alpha", linked = true),
        )
        val beta = Home.Workspace(
            id = "b-main", label = "beta", cwd = "/code/beta",
            worktree = Home.Worktree(key = "repo-b", label = "beta", linked = false),
            github = Home.GitHubRepository(host = "github.com", owner = "org", name = "beta"),
        )
        val all = listOf(alphaMain, alphaLinked, beta)

        val (sameByFolder, otherByFolder) = ComposerChoice.projectWorkspaces(all, "/code/alpha/")
        assertEquals(listOf("a-main", "a-wt"), sameByFolder.map { it.id })
        assertEquals(listOf("b-main"), otherByFolder.map { it.id })

        val (sameByRepo, otherByRepo) = ComposerChoice.projectWorkspaces(
            all, "/other/path", NewSources.Repository("github.com", "org", "beta"),
        )
        assertEquals(listOf("b-main"), sameByRepo.map { it.id })
        assertEquals(listOf("a-main", "a-wt"), otherByRepo.map { it.id })

        val (sameUnknown, otherUnknown) = ComposerChoice.projectWorkspaces(all, "")
        assertTrue(sameUnknown.isEmpty())
        assertEquals(3, otherUnknown.size)

        val filtered = ComposerChoice.withoutSkills(
            listOf(SlashCommand("review"), SlashCommand("skill:project-only"), SlashCommand("compact")),
        )
        assertEquals(listOf("review", "compact"), filtered.map { it.name })
        assertEquals("agy", ComposerChoice.agentCommandKey("Antigravity"))
        assertEquals("", ComposerChoice.agentCommandKey(null))
    }
}
