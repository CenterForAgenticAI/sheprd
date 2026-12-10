#if DEBUG
import SheprdRemoteCore
import SwiftUI

/// Colors, type roles, spacing, radii, and icon sizes.
struct CatalogFoundations: View {
    @Environment(\.appFont) private var appFont

    private static let statuses: [Home.AgentStatus] = [.blocked, .working, .done, .idle, .unknown]
    private static let tones: [Home.PullRequest.Tone] = [.attention, .held, .waiting, .queued, .ready, .merged, .other]

    var body: some View {
        CatalogPageScroll {
            CatalogSection(title: "Agent status", note: "Each comes with a shape too: a rail, a glyph, or the orbit.") {
                swatches(Self.statuses.map { ($0.color, $0.label, $0.railSymbol) })
            }
            CatalogSection(title: "Pull request tones") {
                swatches(Self.tones.map { ($0.color, $0.label, $0.symbol) })
            }
            CatalogSection(title: "Agent tiles") {
                PillFlow(spacing: Tokens.Space.l) {
                    ForEach(AgentMark.all, id: \.self) { mark in
                        VStack(spacing: Tokens.Space.xs) {
                            AgentIcon(agent: mark, size: Tokens.Size.agentIconLarge)
                            Text(mark).font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            CatalogSection(title: "Repository palette", note: "Picked by name, the same on Android.") {
                swatches(Tokens.repo.enumerated().map { ($0.element, "\($0.offset)", nil) })
            }
            CatalogSection(title: "Type roles") { typeRoles }
            CatalogSection(title: "Spacing") {
                ForEach(Self.spaces, id: \.0) { name, value in
                    HStack(spacing: Tokens.Space.l) {
                        Text(name).font(.caption.monospaced()).frame(width: 44, alignment: .leading)
                        Rectangle().fill(.tint).frame(width: value * 4, height: Tokens.Space.l)
                        Text("\(Int(value))").font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                    }
                }
            }
            CatalogSection(title: "Radius") {
                PillFlow(spacing: Tokens.Space.l) {
                    ForEach(Self.radii, id: \.0) { name, value in
                        VStack(spacing: Tokens.Space.xs) {
                            RoundedRectangle(cornerRadius: value).fill(.fill.secondary).frame(width: 56, height: 56)
                            Text("\(name) \(Int(value))").font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            CatalogSection(title: "Icon sizes", note: "Nothing smaller than xs, except the glyph inside a status badge. Every control is at least 44 to tap.") {
                PillFlow(spacing: Tokens.Space.l) {
                    ForEach(Self.icons, id: \.0) { name, value in
                        VStack(spacing: Tokens.Space.xs) {
                            Image(systemName: "bell.badge.fill").font(.system(size: value, weight: .semibold))
                                .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                                .background(.fill.quaternary, in: .rect(cornerRadius: Tokens.Radius.xs))
                            Text("\(name) \(Int(value))").font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func swatches(_ items: [(Color, String, String?)]) -> some View {
        PillFlow(spacing: Tokens.Space.m) {
            ForEach(items.indices, id: \.self) { i in
                CatalogSwatch(color: items[i].0, name: items[i].1, symbol: items[i].2)
            }
        }
    }

    private var typeRoles: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.m) {
            role("screenTitle", Text("Home").font(appFont.font(for: .largeTitle, weight: .bold)))
            role("sectionTitle", Text("Pull requests").font(appFont.font(for: .headline, weight: .semibold)))
            role("rowTitle", Text("Fix relay retry").font(appFont.font(for: .body)))
            role("rowTitle unread", Text("Fix relay retry").font(appFont.font(for: .body, weight: .semibold)))
            role("rowPreview", Text("Tests pass, pushing…").font(appFont.font(for: .subheadline)).foregroundStyle(.secondary))
            role("meta", Text("studio · relay-fix").font(appFont.font(for: .caption)).foregroundStyle(.secondary))
            role("time / count", Text("12m · 3").font(.footnote.monospacedDigit()).foregroundStyle(.secondary))
            role("pill", Pill(text: "tag", color: .blue))
            role("code", Text("cargo test").font(appFont.codeFont()))
        }
    }

    private func role(_ name: String, _ sample: some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
            Text(name).font(.caption.monospaced()).foregroundStyle(.secondary).frame(width: 110, alignment: .leading)
            sample
        }
    }

    private static let spaces: [(String, CGFloat)] = [
        ("xxs", Tokens.Space.xxs), ("xs", Tokens.Space.xs), ("s", Tokens.Space.s), ("m", Tokens.Space.m),
        ("l", Tokens.Space.l), ("xl", Tokens.Space.xl), ("xxl", Tokens.Space.xxl), ("xxxl", Tokens.Space.xxxl),
    ]
    private static let radii: [(String, CGFloat)] = [
        ("xs", Tokens.Radius.xs), ("sm", Tokens.Radius.sm), ("md", Tokens.Radius.md), ("lg", Tokens.Radius.lg), ("xl", Tokens.Radius.xl),
    ]
    private static let icons: [(String, CGFloat)] = [
        ("badge", Tokens.Icon.badge), ("xs", Tokens.Icon.xs), ("sm", Tokens.Icon.sm), ("md", Tokens.Icon.md),
        ("lg", Tokens.Icon.lg), ("xl", Tokens.Icon.xl),
    ]
}
#endif
