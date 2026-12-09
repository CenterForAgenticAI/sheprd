import SheprdRemoteCore
import SwiftUI
import UIKit

extension UsageAgentStyle {
    /// The agent's color, its dark-mode variant in dark mode.
    var color: Color {
        let light = self.light
        let dark = self.dark
        return Color(UIColor { traits in
            UIColor(rgb: traits.userInterfaceStyle == .dark ? dark : light)
        })
    }
}

private extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat((rgb >> 16) & 0xFF) / 255,
            green: CGFloat((rgb >> 8) & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255,
            alpha: 1
        )
    }
}

/// A rounded card on the grouped background, with an optional title.
struct UsageCard<Content: View>: View {
    var title: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let title {
                Text(title).font(.headline)
            }
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

/// Each provider's tightest limit on the picked computer, side by side; a
/// tap opens Limits.
struct UsageLimitsStrip: View {
    let usage: ProviderUsage
    let now: Date
    let open: () -> Void

    var body: some View {
        let readings = usage.sortedProviders(at: now).compactMap { reading in
            reading.tightestWindow.map { (reading, $0) }
        }
        if !readings.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(readings, id: \.0.id) { reading, window in
                        Button(action: open) {
                            limitTile(reading, window)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .scrollClipDisabled()
        }
    }

    private func limitTile(_ reading: ProviderReading, _ window: UsageWindow) -> some View {
        let pace = window.pace(at: now)
        let color = windowBarColor(severity: window.severity, overusing: window.isOverusing(at: now))
        return VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(reading.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                Text(window.label).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Text("\(window.percentLeft)% left")
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(color)
            UsageMeterBar(fillPercent: window.usedPercent, paceMarkerPercent: pace?.expectedPercent, color: color)
            if let left = window.resetsIn(at: now), left > 0 {
                Text("Resets in \(UsageWindow.countdown(left))")
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: 150, alignment: .leading)
        .padding(10)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens Limits")
    }
}

/// The range's total: cost or tokens, how widely spread, and the change.
struct UsageHeadline: View {
    let summary: UsageSummary
    let metric: UsageMetric

    var body: some View {
        let totals = summary.totals
        let current = metric.value(tokens: totals.processed, cost: totals.cost.total)
        let previous = metric.value(tokens: summary.previous.processed, cost: summary.previous.cost.total)
        let change = UsageFormat.change(current: current, previous: previous, range: summary.range)
        UsageCard {
            VStack(alignment: .leading, spacing: 4) {
                Text(metric == .cost ? "Estimated cost" : "Processed tokens")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Text(metric == .cost ? UsageFormat.cost(totals.cost.total) : UsageFormat.tokens(totals.processed))
                    .font(.system(size: 34, weight: .bold, design: .rounded).monospacedDigit())
                    .minimumScaleFactor(0.6)
                    .lineLimit(1)
                Text(UsageFormat.across(sessions: totals.sessions, machines: summary.machineCount))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if let change {
                    Text(change.text)
                        .font(.footnote.weight(.medium).monospacedDigit())
                        .foregroundStyle(change.direction == .up ? Color.orange : Color.secondary)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Agents by share of the range, most first.
struct UsageAgentsCard: View {
    let summary: UsageSummary
    let metric: UsageMetric

    var body: some View {
        let total = summary.agents.reduce(0) { $0 + metric.value(of: $1) }
        UsageCard(title: "Providers") {
            ForEach(summary.agents) { share in
                let style = UsageAgentStyle(agent: share.key)
                HStack(spacing: 8) {
                    Circle().fill(style.color).frame(width: 9, height: 9)
                    Text(style.name).font(.subheadline).lineLimit(1)
                    Text(UsageFormat.percent(total > 0 ? metric.value(of: share) / total : 0))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 6)
                    Text(metric == .cost ? UsageFormat.tokens(share.tokens) : costText(share))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text(metric == .cost ? costText(share) : UsageFormat.tokens(share.tokens))
                        .font(.subheadline.weight(.semibold).monospacedDigit())
                }
                .accessibilityElement(children: .combine)
            }
        }
    }

    private func costText(_ share: UsageShare) -> String {
        share.priced || share.cost > 0 ? UsageFormat.cost(share.cost) : "unpriced"
    }
}

/// The range's totals by token type, two to a row.
struct UsageTotalsGrid: View {
    let summary: UsageSummary

    var body: some View {
        let totals = summary.totals
        let tokens = totals.tokens
        let perStep = summary.bucket == .hour ? "per active hour" : "per active day"
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
            tile("Processed tokens", UsageFormat.tokens(totals.processed),
                 totals.processedPerActive.map { "\(UsageFormat.tokens($0)) \(perStep)" })
            tile("Cache savings", UsageFormat.cost(totals.cacheSavings),
                 totals.savingsMultiple.map { "\(UsageFormat.multiple($0)) what you paid" })
            tile("Cached input", UsageFormat.tokens(tokens.cacheRead),
                 totals.cachedInputShare.map { "\(UsageFormat.percent($0)) of input" })
            tile("Uncached input", UsageFormat.tokens(tokens.input),
                 "\(UsageFormat.tokens(tokens.cacheWrite)) written to cache")
            tile("Output", UsageFormat.tokens(tokens.output),
                 tokens.reasoning > 0 ? "incl. \(UsageFormat.tokens(tokens.reasoning)) reasoning" : nil)
            tile("Unpriced", UsageFormat.tokens(totals.unpriced),
                 "\(UsageFormat.percent(totals.unpricedShare ?? 0)) of tokens, excluded from cost")
        }
    }

    private func tile(_ title: String, _ value: String, _ detail: String?) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.title3.weight(.semibold).monospacedDigit()).lineLimit(1).minimumScaleFactor(0.7)
            Text(detail ?? " ").font(.caption2).foregroundStyle(.secondary).lineLimit(2, reservesSpace: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

/// What the cost went on: one bar split by token type, then fast mode.
struct UsageCostByType: View {
    let totals: UsageTotals

    private var parts: [(label: String, cost: Double, color: Color)] {
        [
            ("Input", totals.cost.input, .blue),
            ("Cache read", totals.cost.cacheRead, .teal),
            ("Cache write", totals.cost.cacheWrite, .purple),
            ("Output", totals.cost.output, .orange),
        ]
    }

    var body: some View {
        let total = totals.cost.total
        UsageCard(title: "Cost by type") {
            GeometryReader { geometry in
                HStack(spacing: 2) {
                    ForEach(parts.filter { $0.cost > 0 }, id: \.label) { part in
                        Rectangle()
                            .fill(part.color)
                            .frame(width: max(2, (geometry.size.width - 6) * part.cost / max(total, 0.0001)))
                    }
                }
                .clipShape(Capsule())
            }
            .frame(height: 10)
            .accessibilityHidden(true)
            ForEach(parts, id: \.label) { part in
                HStack(spacing: 8) {
                    RoundedRectangle(cornerRadius: 2).fill(part.color).frame(width: 9, height: 9)
                    Text(part.label).font(.subheadline)
                    Spacer()
                    Text(UsageFormat.percent(total > 0 ? part.cost / total : 0))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text(UsageFormat.cost(part.cost)).font(.subheadline.monospacedDigit())
                }
                .accessibilityElement(children: .combine)
            }
            if totals.fastCost > 0 {
                Divider()
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Fast mode").font(.subheadline)
                        if totals.fastPremium > 0 {
                            Text("\(UsageFormat.cost(totals.fastPremium)) above standard price")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Text(UsageFormat.cost(totals.fastCost)).font(.subheadline.monospacedDigit())
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

/// Models, machines, or projects: a thin bar each, its tokens and cost.
struct UsageSharesCard: View {
    let title: String
    let shares: [UsageShare]
    let metric: UsageMetric
    var showsAgent = false

    var body: some View {
        let peak = shares.map { metric.value(of: $0) }.max() ?? 0
        UsageCard(title: title) {
            ForEach(shares) { share in
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        if showsAgent, let agent = share.agent {
                            Circle().fill(UsageAgentStyle(agent: agent).color).frame(width: 7, height: 7)
                        }
                        Text(share.label).font(.subheadline).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 6)
                        Text(UsageFormat.tokens(share.tokens))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                        Text(share.priced || share.cost > 0 ? UsageFormat.cost(share.cost) : "unpriced")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(share.priced || share.cost > 0 ? Color.primary : Color.secondary)
                    }
                    GeometryReader { geometry in
                        Capsule()
                            .fill(Color.accentColor.opacity(0.7))
                            .frame(width: max(3, geometry.size.width * (peak > 0 ? metric.value(of: share) / peak : 0)))
                    }
                    .frame(height: 3)
                    .accessibilityHidden(true)
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

/// The range's heaviest sessions.
struct UsageSessionsCard: View {
    let sessions: [UsageSession]

    var body: some View {
        UsageCard(title: "Heaviest sessions") {
            ForEach(sessions) { session in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(session.shownTitle)
                            .font(.subheadline)
                            .foregroundStyle(session.title?.isEmpty == false ? Color.primary : Color.secondary)
                            .lineLimit(1)
                        Text(subtitle(session)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 6)
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(UsageFormat.cost(session.cost)).font(.subheadline.monospacedDigit())
                        Text(UsageFormat.tokens(session.tokens))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
    }

    private func subtitle(_ session: UsageSession) -> String {
        let agent = UsageAgentStyle(agent: session.agent).name
        guard let project = session.project, !project.isEmpty else { return agent }
        return "\(project) · \(agent)"
    }
}
