import SheprdRemoteCore
import SwiftUI

/// Usage > You: the person's own prompts, hours, and habits on one
/// computer. A summary already read shows at once; while another range is
/// read the last one stays, dimmed, with a spinner over it.
struct UsageYouPage<Controls: View>: View {
    let computer: Computer?
    let range: YouSummary.Range
    @ViewBuilder let controls: Controls

    @Environment(AppModel.self) private var model
    /// The last summary shown, kept while another is read.
    @State private var shown: (key: YouSummaryStore.Key, summary: YouSummary)?

    private var store: YouSummaryStore { YouSummaryStore.shared }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                controls
                if let computer {
                    content(computer)
                } else {
                    ContentUnavailableView(
                        "No Computers Paired",
                        systemImage: "desktopcomputer",
                        description: Text("Pair a computer to see your own use of Sheprd.")
                    )
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 24)
        }
        .background(Color(.systemGroupedBackground))
        .refreshable {
            if let key { await store.load(key, model: model) }
        }
        // Runs on every visit and when the computer comes online, so a read
        // that failed while it was connecting, or one gone stale, is redone;
        // then reads again each minute while the page is open. The task
        // ends when the page goes away or the range or computer changes,
        // and the summary on screen stays while each read runs.
        .task(id: fetchTrigger) {
            guard let trigger = fetchTrigger, trigger.online else { return }
            while !Task.isCancelled {
                if store.needsRead(trigger.key) {
                    await store.load(trigger.key, model: model)
                }
                try? await Task.sleep(for: .seconds(YouSummaryStore.freshFor))
            }
        }
        .onChange(of: key.flatMap { store.entries[$0]?.summary }, initial: true) { _, summary in
            if let key, let summary { shown = (key, summary) }
        }
    }

    @ViewBuilder
    private func content(_ computer: Computer) -> some View {
        let entry = key.flatMap { store.entries[$0] }
        if store.tooOld.contains(computer.device), entry?.summary == nil {
            message("Update Sheprd on this computer to see this page.", symbol: "arrow.down.circle")
        } else if let summary = displayed {
            let stale = entry?.summary == nil
            let failed = entry?.error != nil
            // Waits for the range's own summary, so the text matches the card.
            YouShareButton(device: computer.device, summary: summary)
                .disabled(stale)
            VStack(alignment: .leading, spacing: 14) {
                YouSections(summary: summary)
            }
            .opacity(stale ? 0.45 : 1)
            .animation(.easeOut(duration: 0.15), value: stale)
            .overlay(alignment: .top) {
                if stale, !failed { ProgressView("Updating…").font(.footnote).padding(.top, 40) }
            }
            if let error = entry?.error {
                message("Refresh failed: \(error)", symbol: "exclamationmark.triangle.fill")
            }
        } else if let error = entry?.error {
            message("Could not read your history: \(error)", symbol: "exclamationmark.triangle.fill")
        } else if !ProviderUsageCache.isOnline(computer, in: model) {
            message("Your history shows when \(model.displayName(computer)) is back online.", symbol: "wifi.slash")
        } else {
            UsageCard {
                HStack {
                    Spacer()
                    ProgressView("Reading your history…").font(.footnote)
                    Spacer()
                }
                .frame(height: 160)
            }
        }
    }

    private func message(_ text: String, symbol: String) -> some View {
        UsageCard {
            Label(text, systemImage: symbol)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    // MARK: State

    private var key: YouSummaryStore.Key? {
        computer.map { YouSummaryStore.Key(device: $0.device, range: range) }
    }

    /// What reading the summary depends on: what to read, and whether the
    /// computer can answer.
    private struct FetchTrigger: Hashable {
        var key: YouSummaryStore.Key
        var online: Bool
    }

    private var fetchTrigger: FetchTrigger? {
        guard let key, let computer else { return nil }
        return FetchTrigger(key: key, online: ProviderUsageCache.isOnline(computer, in: model))
    }

    /// The summary to draw: the current one, else the last one of the same
    /// computer while the current one is read.
    private var displayed: YouSummary? {
        guard let key else { return nil }
        if let summary = store.entries[key]?.summary { return summary }
        guard let shown, shown.key.device == key.device else { return nil }
        return shown.summary
    }
}
