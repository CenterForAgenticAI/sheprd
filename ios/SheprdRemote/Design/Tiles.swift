import SheprdRemoteCore
import SwiftUI

/// An agent's mark: its logo, the one Sheprd and the web app draw
/// (`assets/icons/agent-*.svg`), on its brand's color (`Tokens.agent`), or
/// on a plain tile for marks without one. With a `status`, a badge in the
/// bottom corner says whether it needs you, works, or finished.
struct AgentIcon: View {
    var agent: String?
    /// `Tokens.Size.agentIconSmall` inline, `agentIconMedium` in rows,
    /// `agentIconLarge` in headers.
    var size: CGFloat = Tokens.Size.agentIconMedium
    var status: Home.AgentStatus?

    private var look: (mark: String, tile: AnyShapeStyle, ink: Color) {
        let mark = AgentMark.named(agent)
        guard let tile = Tokens.agent[mark] else { return (mark, AnyShapeStyle(.fill.secondary), .primary) }
        return (mark, AnyShapeStyle(tile), .white)
    }

    var body: some View {
        let look = look
        Image("Agents/\(look.mark)")
            .resizable()
            .renderingMode(.template)
            .scaledToFit()
            .foregroundStyle(look.ink)
            .frame(width: size * Tokens.Ratio.tileGlyph, height: size * Tokens.Ratio.tileGlyph)
            .frame(width: size, height: size)
            .background(look.tile, in: .rect(cornerRadius: size * Tokens.Ratio.tileRadius))
            .overlay(alignment: .bottomTrailing) {
                if let status, status.badgeSymbol != nil {
                    StatusBadge(status: status).offset(x: 4, y: 4)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(agent ?? "Agent")
            .accessibilityValue(status.flatMap { $0.badgeSymbol == nil ? nil : $0.label } ?? "")
    }
}

/// A status on a disc, ringed in the background so it reads over a tile:
/// a white glyph for needs you, working, or done, and nothing otherwise.
/// The glyph, not only the color, says which, so it holds under
/// Differentiate Without Color.
struct StatusBadge: View {
    var status: Home.AgentStatus

    var body: some View {
        if let symbol = status.badgeSymbol {
            Image(systemName: symbol)
                .font(.system(size: Tokens.Icon.badge, weight: .black))
                .foregroundStyle(.white)
                .frame(width: Tokens.Size.statusBadge, height: Tokens.Size.statusBadge)
                .background(status.color, in: .circle)
                .padding(1.5)
                .background(.background, in: .circle)
                .accessibilityLabel(status.label)
        }
    }
}

/// A repository's initial on a tile, in a color its name picks.
struct RepositoryAvatar: View {
    var label: String
    var size: CGFloat = Tokens.Size.agentIconSmall

    /// The color `label` picks, here and on tag pills, the same on Android.
    static func tint(_ label: String) -> Color {
        Tokens.repoTint(for: label)
    }

    var body: some View {
        Text(label.first.map { String($0).uppercased() } ?? "?")
            .font(.system(size: size * 0.55, weight: .bold, design: .rounded))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Tokens.repoSolid(for: label).gradient, in: .rect(cornerRadius: size * Tokens.Ratio.tileRadius))
            .accessibilityHidden(true)
    }
}

/// A row icon in a colored rounded square, as the system's Settings draws.
struct SettingsIcon: View {
    let symbol: String
    let color: Color

    var body: some View {
        GlyphTile(symbol: symbol, color: color, side: Tokens.Size.settingsTileIOS)
    }
}

/// A white SF Symbol on a colored rounded square, fitted into
/// `Tokens.Ratio.tileGlyph` of the tile whatever its shape, so a wide
/// glyph never spills out and a narrow one is never tiny.
struct GlyphTile: View {
    let symbol: String
    let color: Color
    let side: CGFloat

    var body: some View {
        Image(systemName: symbol)
            .resizable()
            .scaledToFit()
            .fontWeight(.semibold)
            .foregroundStyle(.white)
            .frame(width: side * Tokens.Ratio.tileGlyph, height: side * Tokens.Ratio.tileGlyph)
            .frame(width: side, height: side)
            .background(color, in: .rect(cornerRadius: side * Tokens.Ratio.tileRadius))
            .accessibilityHidden(true)
    }
}
