import SwiftUI

/// The agent's suggested next message (`::next`, `NextStep`), offered just
/// above the composer row: tapping it or its ↑ sends it as the send button
/// would, a long press offers it for editing first, and ✕ puts it away.
struct NextStepPill: View {
    let text: String
    let send: () -> Void
    let edit: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Button(action: send) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Next").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                    // Whole, never truncated: a tap sends every word, so every word shows.
                    Text(text).font(.subheadline).fixedSize(horizontal: false, vertical: true)
                        .multilineTextAlignment(.leading)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Send suggested next message: \(text)")
            .accessibilityAction(named: "Edit", edit)
            .accessibilityAction(named: "Dismiss", dismiss)
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss suggestion")
            Button(action: send) {
                Image(systemName: "arrow.up").font(.body.bold()).frame(width: 32, height: 32)
            }
            .buttonStyle(.glassProminent).buttonBorderShape(.circle)
            // The text's button already says it, with Edit and Dismiss.
            .accessibilityHidden(true)
        }
        .padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 6)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 22))
        .contentShape(.contextMenuPreview, .rect(cornerRadius: 22))
        .contextMenu {
            Button("Send", systemImage: "arrow.up", action: send)
            Button("Edit", systemImage: "pencil", action: edit)
            Button("Dismiss", systemImage: "xmark", action: dismiss)
        }
    }
}
