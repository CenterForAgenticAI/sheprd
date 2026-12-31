import SheprdRemoteCore
import SwiftUI

/// One row below the composer. Keep the bars stationary while scrubbing.
struct CreditLine: View {
    let credit: ChatCredit
    @GestureState private var draggedHour: Int?
    @State private var spokenHour: Int?
    @AccessibilityFocusState private var focused: Bool

    private var selectedHour: Int? { draggedHour ?? spokenHour }

    private func paceColor(_ pace: ChatCredit.Pace) -> Color {
        if pace.exhausted { return Tokens.ToneInk.attention }
        if pace.runsOut != nil { return Tokens.ToneInk.waiting }
        return .secondary
    }

    private func summary(_ spend: String) -> some View {
        HStack(spacing: 0) {
            Text(verbatim: spend)
            if let pace = credit.pace {
                Text(verbatim: (spend.isEmpty ? "" : " · ") + pace.line)
                    .foregroundStyle(paceColor(pace))
            }
        }
    }

    var body: some View {
        HStack(spacing: Tokens.Space.m) {
            if let day = credit.day {
                let count = day.hours.count
                LoadBarStrip(values: day.heights, compact: true, highlightedHour: selectedHour ?? (count - 1))
                    .frame(width: Tokens.Space.xs * CGFloat(count), height: Tokens.Space.xl)
                    .overlay {
                        GeometryReader { proxy in
                            Color.clear.contentShape(Rectangle())
                                .gesture(DragGesture(minimumDistance: 0).updating($draggedHour) { drag, selection, _ in
                                    let fraction = drag.location.x / max(1, proxy.size.width)
                                    selection = min(count - 1, max(0, Int(fraction * CGFloat(count))))
                                })
                        }
                        .frame(height: Tokens.Size.tapTargetIOS)
                        .offset(y: Tokens.Space.s)
                    }
                if let selectedHour {
                    Text(verbatim: day.label(at: selectedHour)).foregroundStyle(.primary)
                } else {
                    ViewThatFits(in: .horizontal) {
                        summary(credit.line)
                        summary(day.label(at: nil))
                        Text(verbatim: day.label(at: nil))
                    }
                }
            } else if let pace = credit.pace {
                ViewThatFits(in: .horizontal) {
                    summary(credit.line)
                    summary(credit.lineWithoutChat)
                    Text(verbatim: pace.line).foregroundStyle(paceColor(pace))
                }
            } else {
                summary(credit.line)
            }
        }
        .font(.footnote.monospacedDigit())
        .foregroundStyle(.secondary)
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tokens.Space.l)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(credit.spokenLine)
        .accessibilityValue(Text(verbatim: selectedHour.flatMap { credit.day?.label(at: $0) } ?? ""))
        .accessibilityFocused($focused)
        .accessibilityActions {
            if let day = credit.day {
                let previous = (spokenHour ?? day.hours.count) - 1
                let next = (spokenHour ?? -1) + 1
                if day.hours.indices.contains(previous) {
                    Button("Previous hour") { spokenHour = previous }
                }
                if day.hours.indices.contains(next) {
                    Button("Next hour") { spokenHour = next }
                }
                if spokenHour != nil {
                    Button("Show 24-hour total") { spokenHour = nil }
                }
            }
        }
        .onChange(of: focused) { if !focused { spokenHour = nil } }
        .onChange(of: draggedHour) { if draggedHour != nil { spokenHour = nil } }
        .onChange(of: credit.day?.hours.last?.start) { spokenHour = nil }
    }
}

/// A model suggested for the draft above the composer: the reason as a
/// caption, then a quiet button that sends the setting. It never switches
/// on its own.
struct CreditSuggestionLine: View {
    let suggestion: ChatCredit.Suggestion
    let use: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: Tokens.Space.m) {
            Text(verbatim: suggestion.text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(suggestion.useLabel, action: use)
                .font(.caption.weight(.semibold))
                .buttonKind(.quiet)
                .frame(minHeight: Tokens.Size.tapTargetIOS)
                .contentShape(.rect)
        }
        .padding(.horizontal, Tokens.Space.l)
    }
}

/// A choice's credit against the current one on a `Pill`: green-ish when
/// cheaper, amber when dearer, neutral otherwise. The number says it too.
struct CreditFactorPill: View {
    let factor: String

    var body: some View {
        switch ChatCredit.lean(factor) {
        case .cheaper:
            Pill(text: factor, color: Tokens.Tone.ready, ink: Tokens.ToneInk.ready, monospacedDigits: true)
        case .dearer:
            Pill(text: factor, color: Tokens.Tone.waiting, ink: Tokens.ToneInk.waiting, monospacedDigits: true)
        case nil:
            Pill(text: factor, look: .neutral, monospacedDigits: true)
        }
    }
}

extension ChatCredit {
    /// A choice's name with its factor after it, for a menu row or a
    /// segment, where a pill cannot go.
    func label(_ name: String, option: String?, choice: String) -> String {
        factor(option, choice).map { "\(name)  \($0)" } ?? name
    }
}
