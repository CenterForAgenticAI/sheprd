import SheprdRemoteCore
import SwiftUI

/// The agent's suggested next message (`::next`, `NextStep`), offered just
/// above the composer row: tapping it or its ↑ sends it as the send button
/// would, a long press offers it for editing first, and ✕ puts it away.
/// One naming a text shortcut (`shortcut`) shows the shortcut's label and
/// sends its whole text. One that runs a `command` shows only its label,
/// and a terminal in place of ↑ when the chat `runs` it; a long press puts
/// the command in the composer, where it reads whole.
struct NextStepPill: View {
    let text: String
    var shortcut = false
    var command: String?
    var runs = false
    var editPrompt: (() -> Void)? = nil
    let send: () -> Void
    let edit: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            if let editPrompt {
                Button(action: editPrompt) {
                    Label("Edit prompt", systemImage: "pencil")
                        .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS)
                        .contentShape(.rect)
                }
                .font(.subheadline.weight(.medium))
                Button(action: send) {
                    Label("Continue", systemImage: "arrow.up")
                        .frame(minHeight: Tokens.Size.tapTargetIOS)
                }
                .font(.subheadline.weight(.medium))
                .buttonStyle(.plain)
                .simultaneousGesture(LongPressGesture().onEnded { _ in edit() })
                .accessibilityAction(named: "Add to draft", edit)
            } else {
                Button(action: send) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Next").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                        SuggestionText(text: text)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(SuggestionText.accessibilityLabel(text, shortcut: shortcut, command: command, runs: runs))
                .simultaneousGesture(LongPressGesture().onEnded { _ in edit() })
                .accessibilityAction(named: "Add to draft", edit)
                .accessibilityAction(named: "Dismiss", dismiss)
            }
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                    .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(editPrompt == nil ? "Dismiss suggestion" : "Keep stopped")
            if editPrompt == nil {
                Button(action: send) {
                    Image(systemName: SuggestionText.icon(command: command, runs: runs)).font(.body.bold()).frame(width: 32, height: 32)
                }
                .buttonStyle(.glassProminent).buttonBorderShape(.circle)
                .simultaneousGesture(LongPressGesture().onEnded { _ in edit() })
                // The text's button already says it, with Add to draft and Dismiss.
                .accessibilityHidden(true)
            }
        }
        .padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 6)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 22))
    }
}

/// The agent's suggested next messages above the composer row: one pill,
/// for a single suggestion, or for several one card
/// with a "Next" header whose ✕ puts them all away, and a row each, best
/// first. Hold to start a draft and tap the remaining rows to add them.
struct NextStepCard: View {
    let suggestions: [NextStep.Suggestion]
    var adding = false
    /// Whether the chat runs commands itself (`Transcript.runsCommands`).
    var runs = false
    var editPrompt: (() -> Void)? = nil
    let send: (NextStep.Suggestion) -> Void
    let edit: ([NextStep.Suggestion]) -> Void
    let dismiss: () -> Void

    var body: some View {
        if !adding, suggestions.count == 1, let one = suggestions.first {
            NextStepPill(
                text: one.label, shortcut: one.shortcut != nil, command: one.run, runs: runs, editPrompt: editPrompt,
                send: { send(one) }, edit: { edit([one]) }, dismiss: dismiss
            )
        } else {
            card
        }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(adding ? "Add to draft" : "Next · Hold to combine")
                    .font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                if suggestions.count > 1 {
                    Button("Add all") { edit(suggestions) }.font(.subheadline.weight(.medium))
                }
                Button(action: dismiss) {
                    Image(systemName: "xmark").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                        .frame(width: 28, height: 28)
                        .contentShape(.circle)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss suggestions")
            }
            .padding(.leading, 16).padding(.trailing, 8)
            ForEach(Array(suggestions.enumerated()), id: \.element.id) { index, suggestion in
                if index > 0 { Divider().padding(.leading, 16) }
                row(suggestion, main: !adding && index == 0)
            }
        }
        .padding(.top, 2).padding(.bottom, 6)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
    }

    private func row(_ text: NextStep.Suggestion, main: Bool) -> some View {
        let activate = { if adding { edit([text]) } else { send(text) } }
        let hold = LongPressGesture().onEnded { _ in edit([text]) }
        return HStack(spacing: 8) {
            Button(action: activate) {
                SuggestionText(text: text.label)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .simultaneousGesture(hold)
            .accessibilityLabel(adding ? "Add to draft: \(text.label)" : SuggestionText.accessibilityLabel(
                text.label, shortcut: text.shortcut != nil, command: text.run, runs: runs
            ))
            .accessibilityAction(named: "Add to draft") { edit([text]) }
            .accessibilityAction(named: "Dismiss suggestions", dismiss)
            actionButton(icon: adding ? "plus" : SuggestionText.icon(command: text.run, runs: runs), main: main, action: activate)
                .simultaneousGesture(hold)
                .accessibilityHidden(true)
        }
        .padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 4)
    }

    @ViewBuilder
    private func actionButton(icon: String, main: Bool, action: @escaping () -> Void) -> some View {
        let symbol = Image(systemName: icon).font(icon == "terminal" ? .footnote.bold() : .body.bold()).frame(width: 32, height: 32)
        if main {
            Button(action: action) { symbol }
                .buttonStyle(.glassProminent).buttonBorderShape(.circle)
        } else {
            Button(action: action) {
                symbol.foregroundStyle(.tint).background(.tint.opacity(0.15), in: .circle)
            }
            .buttonStyle(.plain)
        }
    }
}

/// A suggestion's label, whole and never truncated. One naming a text
/// shortcut shows the shortcut's label, and VoiceOver says it is a
/// shortcut. One that runs a command shows its label alone, and VoiceOver
/// reads the command after it.
private struct SuggestionText: View {
    let text: String

    var body: some View {
        Text(text).font(.subheadline)
            .fixedSize(horizontal: false, vertical: true)
            .multilineTextAlignment(.leading)
    }

    static func icon(command: String?, runs: Bool) -> String {
        command != nil && runs ? "terminal" : "arrow.up"
    }

    static func accessibilityLabel(_ text: String, shortcut: Bool, command: String?, runs: Bool) -> String {
        if let command, runs { return "Run suggested command: \(text). \(command)" }
        return shortcut ? "Send suggested shortcut: \(text)" : "Send suggested next message: \(text)"
    }
}
