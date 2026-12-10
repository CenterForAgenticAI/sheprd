import SheprdRemoteCore
import SwiftUI

/// A row of an agent's action buttons (`::button[label](url)` lines),
/// wrapping to the width on offer: the first filled in the accent color,
/// the others tinted. A tap opens the link through the environment's
/// `openURL`, the handler a tapped Markdown link in the same chat goes
/// through, so screen links, shared files, app installs, and the in-app
/// browser follow the same rules.
struct ActionButtonRow: View {
    let buttons: [ActionButton]
    /// Whether the row holds the message's first button, which is primary.
    var leadsMessage = true
    @Environment(\.openURL) private var openURL
    @State private var taps = 0

    var body: some View {
        PillFlow(spacing: 8) {
            ForEach(Array(buttons.enumerated()), id: \.offset) { index, button in
                if let link = button.link {
                    Button {
                        taps += 1
                        openURL(link)
                    } label: {
                        Text(verbatim: button.label)
                    }
                    .buttonStyle(ActionPillStyle(primary: leadsMessage && index == 0))
                    .accessibilityAddTraits(.isLink)
                }
            }
        }
        .haptic(.impact(weight: .light), trigger: taps)
    }
}

/// A capsule at least 44 points high that dims and shrinks the moment it
/// is pressed.
private struct ActionPillStyle: ButtonStyle {
    let primary: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .lineLimit(2)
            .multilineTextAlignment(.center)
            .foregroundStyle(primary ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .frame(minHeight: 44)
            .background(primary ? AnyShapeStyle(.tint) : AnyShapeStyle(.tint.opacity(0.14)), in: .capsule)
            .overlay {
                if !primary { Capsule().strokeBorder(.tint.opacity(0.35), lineWidth: 1) }
            }
            .contentShape(.capsule)
            .opacity(configuration.isPressed ? 0.7 : 1)
            .scaleEffect(configuration.isPressed ? 0.96 : 1)
            .animation(.easeOut(duration: 0.08), value: configuration.isPressed)
    }
}
