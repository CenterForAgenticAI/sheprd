import SheprdRemoteCore
import SwiftUI

/// Picks a design for the You card of one computer and range, then shares
/// the card with its post text through the system share sheet, so X gets
/// the image attached. Opens at once with placeholders; the summary and
/// each card are read as needed. A tap on Share before they are read shows
/// progress, and the share sheet opens once both are there.
struct YouShareSheet: View {
    let device: String
    let range: YouSummary.Range

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    /// The design last shared, picked first next time.
    @AppStorage(Self.designKey) private var stored = YouCardDesign.preferred.rawValue
    @State private var selection: YouCardDesign = .preferred
    @State private var anchor = ShareAnchor()
    /// Share was tapped before the summary or the card was read.
    @State private var waiting = false
    @State private var error: String?

    static let designKey = "youCardDesign"

    private var cards: YouCardStore { YouCardStore.shared }
    private var you: YouSummaryStore { YouSummaryStore.shared }
    private var youKey: YouSummaryStore.Key { YouSummaryStore.Key(device: device, range: range) }
    private var summary: YouSummary? { you.entries[youKey]?.summary }

    var body: some View {
        NavigationStack {
            content
                .padding(.vertical, Tokens.Space.l)
                .background(ShareAnchorView(anchor: anchor))
                .navigationTitle("Share on X")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close", systemImage: "xmark") { dismiss() }
                    }
                }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .onAppear { selection = YouCardDesign.stored(stored) }
        .task(id: youKey) {
            if you.needsRead(youKey) { await you.load(youKey, model: model) }
        }
        .onChange(of: ready) { _, ready in
            if ready, waiting { present() }
        }
        .onChange(of: failure) { _, failure in
            if waiting, let failure {
                waiting = false
                error = failure
            }
        }
        .onChange(of: reading) { _, reading in
            if !reading { settle() }
        }
    }

    @ViewBuilder
    private var content: some View {
        if cards.tooOld.contains(device) || (you.tooOld.contains(device) && summary == nil) {
            EmptyState(
                symbol: "arrow.down.circle",
                title: "Update Sheprd",
                message: "Update Sheprd on this computer to share your use of it."
            )
        } else {
            CardDesignPicker(
                selection: $selection,
                phase: { cards.phase(key($0)) },
                load: { design in
                    Task { await cards.load(key(design), model: model) }
                },
                preparing: waiting,
                note: note,
                share: share
            )
        }
    }

    private func key(_ design: YouCardDesign) -> YouCardStore.Key {
        YouCardStore.Key(device: device, range: range, design: design)
    }

    /// The line over the button: an error, else what is still read.
    private var note: String? {
        if let error { return error }
        if summary == nil, let failed = you.entries[youKey]?.error {
            return "Could not read your history: \(failed)"
        }
        if waiting, summary == nil { return "Reading your history…" }
        return nil
    }

    /// Whether the post can go: the summary and the picked card are read.
    private var ready: Bool {
        summary != nil && cards.phase(key(selection)).image != nil
    }

    /// Why the post cannot go, once reading the summary or card failed.
    private var failure: String? {
        if case let .failed(reason) = cards.phase(key(selection)) { return reason }
        if summary == nil, let failed = you.entries[youKey]?.error { return "Could not read your history: \(failed)" }
        return nil
    }

    /// Whether the summary or the picked card is still being read.
    private var reading: Bool {
        if you.entries[youKey]?.loading == true { return true }
        if case .loading? = cards.phases[key(selection)] { return true }
        return false
    }

    /// Ends a wait once nothing is read any more: presents the sheet, or
    /// shows why it cannot open. A retry that fails as before changes
    /// neither `ready` nor `failure`, so this runs when the reads end.
    private func settle() {
        guard waiting, !reading else { return }
        if ready {
            present()
            return
        }
        waiting = false
        error = failure ?? "Could not prepare the card. Try again."
    }

    private func share() {
        error = nil
        stored = selection.rawValue
        if ready {
            present()
            return
        }
        waiting = true
        // Reads again whatever failed or is missing; anything under way
        // carries on, and `settle` presents the sheet or says why not once
        // the reads end.
        let card = key(selection)
        let readSummary = summary == nil && you.entries[youKey]?.loading != true
        let cardRead = Task { await cards.load(card, model: model) }
        let summaryRead = readSummary ? Task { await you.load(youKey, model: model) } : nil
        Task {
            await cardRead.value
            await summaryRead?.value
            settle()
        }
    }

    private func present() {
        waiting = false
        guard let summary, let image = cards.phase(key(selection)).image else { return }
        anchor.present(items: [ShareCardItem(image: image), YouFormat.shareText(summary)]) {
            dismiss()
        }
    }
}
