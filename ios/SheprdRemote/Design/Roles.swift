import SheprdRemoteCore
import SwiftUI

extension AgentRole {
    /// The mark on its badge, as an SF Symbol.
    var symbol: String {
        switch icon {
        case "hammer": "hammer.fill"
        case "eye": "eye.fill"
        case "shield": "shield.fill"
        case "map": "map.fill"
        case "bug": "ladybug.fill"
        case "pencil": "pencil"
        case "search": "magnifyingglass"
        case "lightbulb": "lightbulb.fill"
        case "chart": "chart.bar.fill"
        default: "star.fill"
        }
    }

    /// The fill of its badge, and of the message field's edge.
    var fill: Color { Tokens.role[color] ?? Tokens.role["slate"] ?? .gray }

    /// Its color for its name as text.
    var ink: Color { Tokens.roleInk[color] ?? Tokens.roleInk["slate"] ?? .secondary }
}

/// What an agent acts as: a white mark on the role's color, in an agent
/// tile's proportions. An agent in no role shows none. Decorative: its name
/// stands beside it. Matches Android's `RoleBadge`.
struct RoleBadge: View {
    let role: AgentRole
    var side: CGFloat = Tokens.Size.agentIconMedium

    var body: some View {
        GlyphTile(symbol: role.symbol, color: role.fill, side: side)
    }
}

/// The line over the prompt that switched roles: a rule with the new role's
/// badge and name in it.
struct RoleSwitchLine: View {
    let prompt: PromptRole

    var body: some View {
        HStack(spacing: Tokens.Space.m) {
            rule
            if let role = prompt.role { RoleBadge(role: role, side: Tokens.Size.agentIconSmall) }
            Text(prompt.switchText)
                .font(.footnote.weight(.medium))
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .layoutPriority(1)
            rule
        }
        .padding(.vertical, Tokens.Space.s)
        .accessibilityElement(children: .combine)
    }

    private var rule: some View {
        Rectangle().fill(.separator).frame(height: 1).frame(maxWidth: .infinity)
    }
}

/// Who answers a prompt sent in a role: its badge and name, then the agent.
struct RoleByline: View {
    let role: AgentRole
    let agent: String

    var body: some View {
        HStack(spacing: Tokens.Space.m) {
            RoleBadge(role: role, side: Tokens.Size.agentIconSmall)
            Text(role.name).font(.subheadline.weight(.semibold)).foregroundStyle(role.ink).lineLimit(1)
            Text(agent).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(role.name), \(agent)")
    }
}

/// The role a chat's title ribbon starts with, and what its badge opens. A
/// chat in no role has none, and its title is as it is without roles.
struct RibbonRole {
    /// Whether this phone offers roles (Settings > Chats); off until the
    /// person turns it on. A chat already in a role shows it either way.
    static let key = "agentRoles"

    let role: AgentRole
    /// Opens the roles to pick from; nil where the chat cannot change.
    let pick: (() -> Void)?
}

/// The badge at the start of a title ribbon: a tile that opens the roles,
/// with 44 points to tap in the room of 28.
struct RibbonRoleBadge: View {
    let held: RibbonRole

    var body: some View {
        if let pick = held.pick {
            Button(action: pick) {
                RoleBadge(role: held.role)
                    .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .padding(-(Tokens.Size.tapTargetIOS - Tokens.Size.agentIconMedium) / 2)
            .accessibilityIdentifier("chat-role-badge")
            .accessibilityLabel("Role: \(held.role.name)")
            .accessibilityHint("Changes what the agent acts as")
        } else {
            RoleBadge(role: held.role)
        }
    }
}

/// A title ribbon's second line: the role in its color, then the session.
struct RibbonSubtitle: View {
    let held: RibbonRole?
    let subtitle: String

    /// The same words, for VoiceOver.
    static func words(_ held: RibbonRole?, _ subtitle: String) -> String {
        [held?.role.name ?? "", subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    var body: some View {
        if held != nil || !subtitle.isEmpty {
            line.font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
    }

    private var line: Text {
        guard let role = held?.role else { return Text(verbatim: subtitle) }
        let name = Text(verbatim: role.name).foregroundStyle(role.ink).fontWeight(.semibold)
        return subtitle.isEmpty ? name : Text("\(name) · \(subtitle)")
    }
}

extension View {
    /// Edges the message field in the color of the role the next prompt is
    /// sent in.
    func roleEdge(_ role: AgentRole?) -> some View {
        overlay {
            if let role {
                RoundedRectangle(cornerRadius: Tokens.Radius.lg)
                    .strokeBorder(role.fill, lineWidth: 1.5)
                    .allowsHitTesting(false)
            }
        }
    }
}
