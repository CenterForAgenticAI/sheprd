import Charts
import SheprdRemoteCore
import SwiftUI

/// The range's series as stacked bars, one per hour or day, stacked by
/// agent. Touching or dragging across the bars shows a bar's agents over
/// the side of the chart away from the finger.
struct UsageSeriesChart: View {
    let summary: UsageSummary
    let metric: UsageMetric
    @State private var selection: Date?

    private var unit: Calendar.Component { summary.bucket == .hour ? .hour : .day }
    private var step: TimeInterval { summary.bucket == .hour ? 3600 : 86_400 }

    var body: some View {
        let order = summary.stackOrder
        let selected = selectedIndex
        UsageCard {
            legend(order)
            Chart {
                ForEach(Array(summary.series.enumerated()), id: \.offset) { index, point in
                    ForEach(stacked(point, order: order), id: \.agent) { part in
                        BarMark(
                            x: .value("Time", point.startDate, unit: unit),
                            y: .value(metric == .cost ? "Cost" : "Tokens", metric.value(of: part))
                        )
                        .foregroundStyle(by: .value("Agent", part.agent))
                        .opacity(selected == nil || selected == index ? 1 : 0.35)
                    }
                }
            }
            .chartForegroundStyleScale(domain: order, range: order.map { UsageAgentStyle(agent: $0).color })
            .chartLegend(.hidden)
            .chartXAxis(.hidden)
            .chartXScale(domain: domain)
            .chartYAxis {
                AxisMarks(position: .trailing, values: .automatic(desiredCount: 3)) { value in
                    AxisGridLine()
                    AxisValueLabel {
                        if let amount = value.as(Double.self) { Text(metric.text(amount)) }
                    }
                }
            }
            .chartXSelection(value: $selection)
            .frame(height: 170)
            .overlay(alignment: overlayAlignment(selected)) {
                if let selected {
                    detail(summary.series[selected], order: order)
                        .frame(width: 190)
                        .padding(10)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .allowsHitTesting(false)
                }
            }
            .accessibilityLabel(accessibilityText)
            HStack {
                Text(label(summary.series.first))
                Spacer()
                Text(label(summary.series.last))
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
        .sensoryFeedback(.selection, trigger: selected)
    }

    /// From the first bucket's start to the last one's end.
    private var domain: ClosedRange<Date> {
        let first = summary.series.first?.startDate ?? Date(timeIntervalSince1970: TimeInterval(summary.since) / 1000)
        let last = summary.series.last?.startDate ?? first
        return first...last.addingTimeInterval(step)
    }

    /// Away from the finger: right of a bar in the left half, else left.
    private func overlayAlignment(_ selected: Int?) -> Alignment {
        guard let selected else { return .top }
        return selected < summary.series.count / 2 ? .topTrailing : .topLeading
    }

    /// The bucket under the finger, if any.
    private var selectedIndex: Int? {
        guard let selection else { return nil }
        return summary.series.lastIndex { $0.startDate <= selection }
    }

    /// A point's agents in stacking order.
    private func stacked(_ point: UsagePoint, order: [String]) -> [UsageAgentPoint] {
        point.agents.sorted { lhs, rhs in
            (order.firstIndex(of: lhs.agent) ?? order.count) < (order.firstIndex(of: rhs.agent) ?? order.count)
        }
    }

    private func legend(_ order: [String]) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 110), alignment: .leading)], alignment: .leading, spacing: 6) {
            ForEach(order, id: \.self) { agent in
                let style = UsageAgentStyle(agent: agent)
                HStack(spacing: 6) {
                    Circle().fill(style.color).frame(width: 8, height: 8)
                    Text(style.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }

    private func detail(_ point: UsagePoint, order: [String]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label(point)).font(.caption.weight(.semibold))
                Spacer()
                Text(metric.text(metric.value(tokens: point.tokens, cost: point.cost), compact: false))
                    .font(.caption.weight(.semibold).monospacedDigit())
            }
            if point.agents.isEmpty {
                Text("No usage").font(.caption).foregroundStyle(.secondary)
            }
            ForEach(stacked(point, order: order), id: \.agent) { part in
                let style = UsageAgentStyle(agent: part.agent)
                HStack(spacing: 6) {
                    Circle().fill(style.color).frame(width: 8, height: 8)
                    Text(style.name).font(.caption)
                    Spacer()
                    Text(metric == .cost ? UsageFormat.tokens(part.tokens) : UsageFormat.compactCost(part.cost))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text(metric.text(metric.value(of: part), compact: false))
                        .font(.caption.monospacedDigit())
                }
            }
        }
    }

    private func label(_ point: UsagePoint?) -> String {
        guard let point else { return "" }
        return summary.bucket == .hour
            ? point.startDate.formatted(.dateTime.weekday(.abbreviated).hour())
            : point.startDate.formatted(.dateTime.month(.abbreviated).day())
    }

    private var accessibilityText: String {
        let busiest = summary.series.max { metric.value(tokens: $0.tokens, cost: $0.cost) < metric.value(tokens: $1.tokens, cost: $1.cost) }
        guard let busiest, !busiest.agents.isEmpty else { return "No usage in this range" }
        let amount = metric.text(metric.value(tokens: busiest.tokens, cost: busiest.cost), compact: false)
        return "Usage over \(summary.range.rawValue), busiest \(label(busiest)) at \(amount)"
    }
}
