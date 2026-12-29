import Foundation
@testable import SheprdRemoteCore
import Testing

@Suite struct UpdateTurnsTests {
    /// Stands in for the Rust reader: `passed`, `failed`, or the person's words.
    private func digest(_ entry: Entry) -> UpdateDigest? {
        guard case let .user(text, _) = entry.kind else { return nil }
        let parts = text.split(separator: " ")
        guard parts.count == 2, parts[0].hasPrefix("#") else { return nil }
        let subject = String(parts[0])
        return parts[1] == "passed"
            ? .init(kind: .pullRequests, mark: .passed, text: "\(subject) · A check passed", passing: .init(subject: subject, count: 1))
            : .init(kind: .pullRequests, mark: .failed, text: "\(subject) · A check failed")
    }

    private func turn(_ id: UInt64, _ prompt: String, _ reply: String = "Noted.", end: TurnEnd = .done, tool: Tool? = nil) -> [Entry] {
        var entries = [Entry(id: EntryId(id), kind: .user(text: prompt, files: 0))]
        if let tool { entries.append(Entry(id: EntryId(id + 1), kind: .tool(tool))) }
        entries.append(Entry(id: EntryId(id + 2), kind: .agent(text: reply)))
        entries.append(Entry(id: EntryId(id + 3), kind: .turn(TurnSummary(durationMs: 1000, endedMs: id * 60000, end: end))))
        return entries
    }

    private func fold(_ entries: [Entry], opened: Set<EntryId> = []) -> UpdateTurns {
        UpdateTurns(ChatTurns.split(entries), opened: opened, digest: digest)
    }

    @Test func passingChecksFoldIntoTheLastOfTheirRun() throws {
        let entries = turn(10, "Fix it") + turn(20, "#7 passed") + turn(30, "#7 passed") + turn(40, "#7 passed")
        let updates = fold(entries)
        #expect(updates.turns.compactMap(\.first?.id) == [10, 40])
        let line = try #require(updates.lines[40])
        #expect(line.digest.text == "#7 · 3 checks passed")
        #expect(line.earlier == 2)
        #expect(line.from == Date(timeIntervalSince1970: 1200))
        #expect(line.to == Date(timeIntervalSince1970: 2400))
        #expect(updates.folded[22] == 40)

        // Opened, each has its own line again; it stays open as it grows.
        let opened = fold(entries + turn(50, "#7 passed"), opened: [40])
        #expect(opened.turns.compactMap(\.first?.id) == [10, 20, 30, 40, 50])
        #expect(opened.lines[50]?.isOpen == true)
        #expect(opened.lines[50]?.digest.text == "#7 · A check passed")
        #expect(opened.folded.isEmpty)
        // Hiding them again forgets this run's opening, whichever turn led it.
        #expect(opened.lines[50]?.run == [20, 30, 40, 50])
    }

    @Test func hidingOneRunLeavesAnotherOpen() throws {
        let entries = turn(10, "#7 passed") + turn(20, "#7 passed") + turn(30, "Fix it") + turn(40, "#7 passed") + turn(50, "#7 passed")
        let both: Set<EntryId> = [20, 50]
        let run = try #require(fold(entries, opened: both).lines[20]?.run)
        let left = fold(entries, opened: both.subtracting(run))
        #expect(left.turns.compactMap(\.first?.id) == [20, 30, 40, 50])
        #expect(left.lines[50]?.isOpen == true)
    }

    @Test func onlyTurnsWithNothingToSeeFold() throws {
        let edit = try JSONDecoder().decode(Tool.self, from: Data(#"{"call_id":"e","title":"Edit","kind":"edit"}"#.utf8))
        let delete = try JSONDecoder().decode(Tool.self, from: Data(#"{"call_id":"d","title":"Delete","kind":"delete"}"#.utf8))
        let move = try JSONDecoder().decode(Tool.self, from: Data(#"{"call_id":"m","title":"Move","kind":"move"}"#.utf8))
        let shot = try JSONDecoder().decode(Tool.self, from: Data(
            #"{"call_id":"s","title":"Look","kind":"read","content":[{"type":"image","image":{"data":"","mime_type":"image/png"}}]}"#.utf8))
        for turns in [
            turn(20, "#7 passed", tool: delete) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool: move) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool: shot) + turn(30, "#7 passed"),
            turn(20, "#7 failed") + turn(30, "#7 passed"),
            turn(20, "#8 passed") + turn(30, "#7 passed"),
            turn(20, "#7 passed", end: .failed) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool: edit) + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Pick:\n```html\n<b>A</b>\n```") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Pick:\n~~~sheprd-luau\nreturn 1\n~~~") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Look: ![the page](/tmp/a.png)") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Watch:\n\n[the page](/tmp/a.mp4)") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Ready.\n::button[Open](https://example.com)") + turn(30, "#7 passed"),
        ] {
            #expect(fold(turns).turns.compactMap(\.first?.id) == [20, 30])
        }
        #expect(fold(turn(20, "#7 passed", "Ok.\n::next Merge it") + turn(30, "#7 passed")).turns.count == 1)
    }

    @Test func anUpdateThatJoinsThePersonsTurnKeepsItsFooter() {
        let steered = Array(turn(10, "Fix it").dropLast()) + turn(20, "#7 passed") + turn(30, "#7 passed")
        let updates = fold(steered)
        #expect(updates.turns.compactMap(\.first?.id) == [10, 20, 30])
        #expect(updates.plain == [30])
    }

    @Test func anUpdatesLineStandsForItsDividerAndFooterAndIsNeverPinned() {
        let entries = turn(10, "Fix it") + turn(20, "#7 passed") + turn(30, "#7 failed", end: .failed)
        let snapshot = ChatRowCache().snapshot(entries: entries, shownTurns: 5, filter: TurnFilterState(), digest: digest)
        #expect(snapshot.rows.map(\.id) == [
            .prompt(10), .markdownBlock(12, 0), .entry(13),
            .prompt(20), .markdownBlock(22, 0),
            .prompt(30), .markdownBlock(32, 0), .entry(33),
        ])
        // A link to an end no row draws leads to the reply before it.
        #expect(snapshot.ends == [23: 22])
        #expect(snapshot.latestPrompt?.id == 10)
        #expect(snapshot.latestTurnId == 30)
    }

    @Test func pullRequestsOfTwoRepositoriesWithOneNumberStayApart() {
        let entries = turn(20, "acme/app") + turn(30, "other/lib")
        let updates = UpdateTurns(ChatTurns.split(entries)) { entry in
            guard case let .user(repo, _) = entry.kind else { return nil }
            return .init(kind: .pullRequests, mark: .passed, text: "#7 · A check passed",
                         passing: .init(subject: "#7", count: 1, about: "\(repo)#7"))
        }
        #expect(updates.turns.count == 2)
    }

    @Test func openingAnUpdateShowsItsTurnWhileOnlyPromptsDo() {
        var filter = TurnFilterState()
        #expect(!filter.peekChanges(20, open: true))
        filter.toggleFilter()
        #expect(filter.peekChanges(20, open: true))
        filter.togglePeek(20)
        // From its news to its full text it stays as it is.
        #expect(!filter.peekChanges(20, open: true))
        #expect(filter.peekChanges(20, open: false))
    }

    @Test func aRunOfUpdatesCountsAsOneShownTurn() {
        let entries = turn(10, "Fix it") + turn(20, "#7 passed") + turn(30, "#7 passed")
        let snapshot = ChatRowCache().snapshot(entries: entries, shownTurns: 2, filter: TurnFilterState(), digest: digest)
        #expect(snapshot.hidden == 0)
    }

    @Test func aRowsUpdateReadsFromTheComputersWireForm() throws {
        let json = ##"{"kind":"pull_requests","mark":"passed","text":"#7 · A check passed","passing":{"subject":"#7","count":1}}"##
        let digest = try JSONDecoder().decode(UpdateDigest.self, from: Data(json.utf8))
        #expect(digest == .init(kind: .pullRequests, mark: .passed, text: "#7 · A check passed", passing: .init(subject: "#7", count: 1)))
        // One a newer computer words otherwise must not lose the whole list.
        let newer = try JSONDecoder().decode(UpdateDigest.self, from: Data(#"{"kind":"moon","mark":"full","text":"Hi"}"#.utf8))
        #expect(newer == .init(kind: .other, mark: .note, text: "Hi"))
    }
}
