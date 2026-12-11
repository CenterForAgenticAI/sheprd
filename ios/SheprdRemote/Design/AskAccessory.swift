import SheprdRemoteCore
import SwiftUI

/// The bar above a phone's tabs (`tabViewBottomAccessory`): a quick question
/// to an agent across it, and New Workspace as a button at its end. While
/// the tabs are minimized beside it after scrolling down, only Ask shows,
/// with New Workspace on a long press.
struct AskAccessory: View {
    /// A stack, as the Workspaces tab's mark, gaining one. Not a bare +,
    /// which in a chat's composer, shaped like this bar, attaches pictures
    /// and text.
    private static let createSymbol = "rectangle.stack.badge.plus"

    /// The agent asked last, whose mark leads the bar.
    var agent: String?
    var enabled = true
    var ask: () -> Void
    var create: () -> Void
    @Environment(\.tabViewBottomAccessoryPlacement) private var placement

    var body: some View {
        Group {
            if placement == .inline {
                Button(action: ask) {
                    Label("Ask", systemImage: "text.bubble").labelStyle(.titleAndIcon)
                        .font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .contentShape(.rect)
                }
                .contextMenu { Button("New Workspace", systemImage: Self.createSymbol, action: create) }
                .accessibilityLabel("Ask anything")
                .accessibilityAction(named: "New Workspace", create)
                .accessibilityIdentifier("ask")
            } else {
                HStack(spacing: 0) {
                    Button(action: ask) {
                        HStack(spacing: Tokens.Space.m) {
                            AgentIcon(agent: agent ?? "claude", size: Tokens.Size.agentIconSmall)
                            Text("Ask anything…").foregroundStyle(.secondary)
                                .lineLimit(1)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .padding(.leading, Tokens.Space.xl)
                        .frame(maxHeight: .infinity)
                        .contentShape(.rect)
                    }
                    .accessibilityLabel("Ask anything")
                    .accessibilityIdentifier("ask")
                    Divider().padding(.vertical, Tokens.Space.l)
                    Button(action: create) {
                        Image(systemName: Self.createSymbol).font(.body.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                            .frame(width: 52).frame(maxHeight: .infinity)
                            .contentShape(.rect)
                    }
                    .accessibilityLabel("New Workspace")
                    .accessibilityIdentifier("newWorkspace")
                }
            }
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

/// A choice under a field: its mark, its value, and that it opens a menu.
struct ChoiceChip<Mark: View>: View {
    var title: String
    @ViewBuilder var mark: Mark

    var body: some View {
        HStack(spacing: 6) {
            mark
            Text(title).lineLimit(1)
            Image(systemName: "chevron.down").font(.caption2.bold()).foregroundStyle(.secondary)
        }
        .font(.subheadline)
        .foregroundStyle(.primary)
        .padding(.horizontal, Tokens.Space.l)
        .frame(minHeight: 34)
        .background(.fill.tertiary, in: .capsule)
        .fixedSize()
        .frame(minHeight: Tokens.Size.tapTargetIOS)
        .contentShape(.rect)
    }
}
