#if DEBUG
import SheprdRemoteCore
import SwiftUI

/// The running line in each of its states, and the sheet that sets a limit.
struct CatalogTimeLimit: View {
    @State private var picking = false
    private let opened = Date.now

    private func limit(_ seconds: Double) -> TimeLimit {
        TimeLimit(endsMs: UInt64((opened.timeIntervalSince1970 + seconds) * 1000))
    }

    var body: some View {
        let working = RunningLine.Working(startedMs: UInt64((opened.timeIntervalSince1970 - 1081) * 1000), tools: [])
        CatalogSection(title: "Running line", note: "Above the composer. With a time limit it ends with the time left, which opens a menu; red in the last minute, alone between turns.") {
            VStack(spacing: Tokens.Space.l) {
                RunningLine(working: working, limit: nil)
                RunningLine(working: working, limit: limit(2519), change: change)
                RunningLine(working: working, limit: limit(48), change: change)
                RunningLine(working: nil, limit: limit(2519), change: change)
                RunningLine(working: nil, limit: TimeLimit(endsMs: 0, reached: true), change: change)
            }
            .padding(.horizontal, -Tokens.Space.xl)
            Button("Set a time limit") { picking = true }
        }
        .sheet(isPresented: $picking) { TimeLimitSheet(running: false) { _ in } }
    }

    private func change(_ action: TimeLimitMenu.Action) {
        if action == .pick { picking = true }
    }
}
#endif
