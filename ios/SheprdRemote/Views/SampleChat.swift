import Foundation
import SheprdRemoteCore

// A made-up chat for the demo and the simulator loop's `-sampleChat YES`, so screenshots
// of the chat screen show no one's real prompts. No computer sends it.

extension PaneKey {
    static let sample = PaneKey(device: "sample", pane: "sample")
    #if DEBUG
    static let benchSample = PaneKey(device: "sample", pane: "bench")
    #endif
}

extension Transcript {
    /// An earlier turn, then a prompt longer than three lines and an answer
    /// long enough to scroll it away, which suggests three next messages.
    static var sample: Transcript {
        var transcript = Transcript(agent: "Claude Code")
        transcript.status = .idle
        // Other installed agents, so its session sheet offers a switch.
        transcript.harnesses = try? JSONDecoder().decode(
            Harnesses.self, from: Data(#"{"available":["claude","codex","gemini"],"current":"claude"}"#.utf8))
        sampleSettings(&transcript)
        transcript.entries = [
            Entry(id: 1, kind: .user(text: "Add a dark mode toggle to the settings screen.", files: 0)),
            Entry(id: 2, kind: .agent(text: "Done: Settings has an Appearance row with System, Light, and Dark.")),
            Entry(id: 3, kind: .user(text: """
            The weather widget shows yesterday's forecast after the phone wakes up. \
            Find out why the timeline doesn't refresh, fix it so the widget reloads \
            when the app gets new data in the background, and add a test that covers \
            the stale case. Keep the refresh budget under the system's daily limit.
            """, files: 0)),
        ] + sampleEdits(from: 10) + [
            Entry(id: 4, kind: .agent(text: """
            ## Why it was stale

            The widget's timeline ends at midnight with a `.never` policy, so \
            WidgetKit only reloads it when the app asks. The background refresh \
            task fetched new forecasts into the shared container but never called \
            `WidgetCenter.shared.reloadTimelines(ofKind:)`.

            ## The fix

            - The refresh task now reloads the forecast widget after it saves new data.
            - It only reloads when the forecast changed, comparing the saved \
            `Forecast.revision`, which keeps the reloads well inside the daily budget.
            - The timeline policy is `.after(nextHour)`, so a missed background \
            refresh still recovers within the hour.

            ## The test

            `ForecastWidgetTests.testReloadsAfterBackgroundFetch` saves a forecast, \
            runs the refresh task against a stub fetcher that returns a newer one, \
            and checks the timeline provider returns the new entry. A second test \
            checks that an unchanged forecast does not ask for a reload.

            ## Checked

            - `swift test`: 148 tests pass.
            - In the simulator, after **Debug › Simulate Background Fetch**, \
            the widget showed today's forecast within a second.
            - Over a day of background fetches the widget asked for 9 reloads, \
            against a budget of 40 to 70.

            ::next Commit and open a PR
            ::next Run the widget tests 50 times to confirm they are stable
            ::next Apply the same fix to the Android widget
            """)),
        ]
        // Ended three minutes ago, so the turn shows when it was sent and ended.
        let endedMs = UInt64(Date.now.addingTimeInterval(-180).timeIntervalSince1970 * 1000)
        if let data = #"{"duration_ms":262000,"ended_ms":\#(endedMs),"end":"done"}"#.data(using: .utf8),
           let summary = try? JSONDecoder().decode(TurnSummary.self, from: data) {
            transcript.entries.append(Entry(id: 30, kind: .turn(summary)))
        }
        return transcript
    }

    /// The fix's edits, several to one file, so the turn's changes fold
    /// into one row per file.
    private static func sampleEdits(from id: UInt64) -> [Entry] {
        let edits: [(file: String, old: String, new: String)] = [
            ("RefreshTask.swift", "try store.save(forecast)",
             "try store.save(forecast)\nif forecast.revision != saved {\n    WidgetCenter.shared.reloadTimelines(ofKind: kind)\n}"),
            ("ForecastProvider.swift", "Timeline(entries: entries, policy: .never)",
             "Timeline(entries: entries, policy: .after(nextHour))"),
            ("RefreshTask.swift", "let saved = 0", "let saved = store.forecast?.revision"),
            ("Forecast.swift", "struct Forecast: Codable {", "struct Forecast: Codable {\n    var revision: Int"),
            ("ForecastWidgetTests.swift", "",
             "func testReloadsAfterBackgroundFetch() async throws {\n    let fetcher = StubFetcher(newer: true)\n    try await RefreshTask(fetcher).run()\n    XCTAssertEqual(center.reloads, 1)\n}"),
            ("RefreshTask.swift", "func run() async throws {",
             "func run() async throws {\n    guard budget.allowsReload else { return }"),
        ]
        return edits.enumerated().compactMap { offset, edit -> Entry? in
            let path = "Widget/\(edit.file)"
            let tool: [String: Any] = [
                "call_id": "edit-\(offset)", "title": "Edit \(edit.file)", "kind": "edit",
                "status": "completed", "locations": [path],
                "content": [["type": "diff", "path": path, "old": edit.old, "new": edit.new]],
            ]
            guard let data = try? JSONSerialization.data(withJSONObject: tool),
                  let decoded = try? JSONDecoder().decode(Tool.self, from: data) else { return nil }
            return Entry(id: EntryId(id + UInt64(offset)), kind: .tool(decoded))
        }
    }

    #if DEBUG
    /// A long, realistic multi-turn coding chat for scroll benchmarking
    /// (`-sampleChat bench`): 5 rich turns (~100+ markdown blocks with
    /// headings, paragraphs, inline code, lists, code blocks, quotes,
    /// folded tool steps, and folded diffs).
    static var benchSample: Transcript {
        var transcript = Transcript(agent: "Claude Code")
        transcript.status = .idle
        var nextID: UInt64 = 1
        var entries: [Entry] = []
        let topics = [
            ("Profile the scroll hitches in the iOS client", "HomeListController.swift", "UITableView"),
            ("Fix relay reconnection drops after wake from sleep", "RelaySession.swift", "NWConnection"),
            ("Add incremental diff caching for large workspaces", "ChangesScreen.swift", "ChangeList"),
            ("Make markdown rendering fast during live streaming", "ChatTableController.swift", "NSAttributedString"),
            ("Ensure keyboard avoidance never jumps while reading", "Composer.swift", "UITextView"),
        ]
        let endedMs = UInt64(Date.now.addingTimeInterval(-120).timeIntervalSince1970 * 1000)
        for (turnIndex, topic) in topics.enumerated() {
            entries.append(Entry(id: EntryId(nextID), kind: .user(text: """
            \(topic.0). Check why frames drop above 16.6 ms when scrolling fast \
            through long transcripts, measure with Instruments first, and keep \
            memory bounded under \(50 + turnIndex * 10) MB.
            """, files: 0)))
            nextID += 1
            let edits = sampleEdits(from: nextID)
            entries.append(contentsOf: edits)
            nextID += UInt64(edits.count + 2)
            let answer = """
            ## Root cause in `\(topic.1)`

            Profiling with Time Profiler showed two main bottlenecks during rapid \
            flings: repeated **SwiftUI view-graph invalidation** on every 300 ms \
            status report, and on-the-fly layout measurement inside `\(topic.2)`.

            > Every frame spent 12–28 ms inside `AG::Graph::UpdateStack::update()` \
            > and trait propagation even when none of the visible rows changed.

            ### Measured breakdown

            - **Inline parsing**: `InlineMarkdown.attributed(_:)` ran on every body \
            re-evaluation instead of caching the finished `NSAttributedString` per \
            style and content hash.
            - **Height estimation**: self-sizing cells re-measured multiline text \
            during fast scrolling, causing content-offset jitter near the bottom.
            - **Trait cascades**: reading `@Observable` properties inside \
            `updateUIViewController` made SwiftUI push trait changes down every \
            mounted cell on each tick.

            ```swift
            // Cache measured heights per (rowID, width, styleVersion) so
            // tableView(_:heightForRowAt:) returns in O(1) while scrolling.
            func height(for id: RowID, width: CGFloat) -> CGFloat {
                if let cached = heights[id] { return cached }
                let h = measure(id, width: width)
                heights[id] = h
                return h
            }
            ```

            ### Changes applied

            1. Moved `\(topic.1)` to a dedicated `UITableView` backed by a diffable \
            data source and `ModelFollower` outside SwiftUI's dependency graph.
            2. Deferred live updates while dragging, tracking, or decelerating so \
            nothing jumps under the user's finger.
            3. Pre-rendered recurring icons, badges, and rounded backgrounds into \
            shared bitmaps keyed by trait collection.

            ### Verification

            - Ran the simulator scroll benchmark across 3 fresh launches (`-O`).
            - Verified light mode, dark mode, and Dynamic Type scaling in \
            `\(topic.1)`.
            - Checked `git diff --check` and `just check-file-size` with zero \
            warnings.
            """
            entries.append(Entry(id: EntryId(nextID), kind: .agent(text: answer)))
            nextID += 1
            if let data = #"{"duration_ms":\#(95000 + turnIndex * 14000),"ended_ms":\#(endedMs),"end":"done"}"#.data(using: .utf8),
               let summary = try? JSONDecoder().decode(TurnSummary.self, from: data) {
                entries.append(Entry(id: EntryId(nextID), kind: .turn(summary)))
                nextID += 1
            }
        }
        transcript.entries = entries
        return transcript
    }
    #endif
}

extension Transcript {
    /// A mode setting beside the older list of modes, as some agents send
    /// both, a thinking level, and a model. `-sampleModes long` has more
    /// modes, with longer names, than a segmented control holds.
    private static func sampleSettings(_ transcript: inout Transcript) {
        var modes = #"""
        {"id":"default","name":"Default","description":"Ask before edits and commands."},
        {"id":"edits","name":"Accept edits","description":"Approve file edits in the workspace without asking."},
        {"id":"plan","name":"Plan","description":"Read and plan, without changing anything."}
        """#
        #if DEBUG
        if UserDefaults.standard.string(forKey: "sampleModes") == "long" {
            modes += #"""
            ,{"id":"dont-ask","name":"Don't Ask","description":"Decline whatever is not already allowed."},
            {"id":"bypass","name":"Bypass Permissions","description":"Run every tool without asking."}
            """#
        }
        #endif
        transcript.modes = try? JSONDecoder().decode(
            Modes.self, from: Data(#"{"available":[\#(modes)],"current":"edits"}"#.utf8))
        transcript.options = (try? JSONDecoder().decode([ConfigOption].self, from: Data(#"""
        [{"id":"model","name":"Model","category":"model","kind":{"type":"select","current":"opus",
          "choices":[{"id":"opus","name":"Opus 5.5"},{"id":"sonnet","name":"Sonnet 5.5"}]}},
         {"id":"mode","name":"Mode","category":"mode","kind":{"type":"select","current":"edits","choices":[\#(modes)]}},
         {"id":"effort","name":"Thinking","category":"thought_level","kind":{"type":"select","current":"high",
          "choices":[{"id":"low","name":"Low"},{"id":"medium","name":"Medium"},{"id":"high","name":"High"},{"id":"max","name":"Extra"}]}}]
        """#.utf8))) ?? []
    }
}
