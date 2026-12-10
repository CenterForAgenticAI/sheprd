import Charts
import SheprdRemoteCore
import SwiftUI

/// The colors the You page draws you and your agents in, as on the desktop.
enum YouColors {
    static let you = UsageAgentStyle(name: "You", light: 0x2E9E84, dark: 0x8FDCC8).color
    static let agents = UsageAgentStyle(name: "Agents", light: 0xD45A9A, dark: 0xF2B8DC).color
}

/// Hours per day: yours under your agents', a bar per day. Touching or
/// dragging across the bars names that day's hours and prompts.
struct YouHoursChart: View {
    let summary: YouSummary
    @State private var selection: Date?

    private static let hour = 3_600_000.0

    var body: some View {
        let days = summary.days
        let selected = selectedIndex
        UsageCard(title: "Hours per day") {
            Group {
                if let selected {
                    Text(detail(days[selected]))
                        .font(.caption.weight(.medium).monospacedDigit())
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                } else {
                    legend
                }
            }
            .frame(height: 16, alignment: .leading)
            Chart {
                ForEach(Array(days.enumerated()), id: \.offset) { index, day in
                    BarMark(
                        x: .value("Day", day.date, unit: .day),
                        y: .value("Hours", Double(day.activeMs) / Self.hour)
                    )
                    .foregroundStyle(by: .value("Who", "You"))
                    .opacity(selected == nil || selected == index ? 1 : 0.35)
                    BarMark(
                        x: .value("Day", day.date, unit: .day),
                        y: .value("Hours", Double(day.agentMs) / Self.hour)
                    )
                    .foregroundStyle(by: .value("Who", "Agents"))
                    .opacity(selected == nil || selected == index ? 1 : 0.35)
                }
            }
            .chartForegroundStyleScale(domain: ["You", "Agents"], range: [YouColors.you, YouColors.agents])
            .chartLegend(.hidden)
            .chartXAxis(.hidden)
            .chartXScale(domain: domain)
            .chartYAxis {
                AxisMarks(position: .trailing, values: .automatic(desiredCount: 3)) { value in
                    AxisGridLine()
                    AxisValueLabel {
                        if let hours = value.as(Double.self) { Text("\(Int(hours.rounded())) h") }
                    }
                }
            }
            .chartXSelection(value: $selection)
            // Days fall on the summary's fixed-offset midnights; bin them
            // in that zone, not the phone's.
            .environment(\.calendar, summary.calendar)
            .environment(\.timeZone, summary.timeZone)
            .frame(height: 170)
            .accessibilityLabel(accessibilityText)
            HStack {
                Text(days.first.map { summary.dayLabel($0.at) } ?? "")
                Spacer()
                Text(days.last.map { summary.dayLabel($0.at) } ?? "")
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
        .sensoryFeedback(.selection, trigger: selected)
    }

    private var legend: some View {
        HStack(spacing: 12) {
            key("You", YouColors.you)
            key("Agents", YouColors.agents)
        }
    }

    private func key(_ text: String, _ color: Color) -> some View {
        HStack(spacing: 5) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(text).font(.caption).foregroundStyle(.secondary)
        }
    }

    /// From the first day's start to the last one's end.
    private var domain: ClosedRange<Date> {
        let first = summary.days.first?.date ?? Date(timeIntervalSince1970: TimeInterval(summary.since) / 1000)
        let last = summary.days.last?.date ?? first
        return first...last.addingTimeInterval(86_400)
    }

    /// The day under the finger, if any.
    private var selectedIndex: Int? {
        guard let selection else { return nil }
        return summary.days.lastIndex { $0.date <= selection }
    }

    /// `Nov 15 · you 1.2 h · agents 3.6 h · 46 prompts`.
    private func detail(_ day: YouDay) -> String {
        let prompts = day.prompts == 1 ? "one prompt" : "\(YouFormat.count(day.prompts)) prompts"
        return "\(summary.dayLabel(day.at)) · you \(YouFormat.duration(day.activeMs)) · agents \(YouFormat.duration(day.agentMs)) · \(prompts)"
    }

    private var accessibilityText: String {
        let busiest = summary.days.max { $0.activeMs + $0.agentMs < $1.activeMs + $1.agentMs }
        guard let busiest, busiest.activeMs + busiest.agentMs > 0 else { return "No hours in this range" }
        return "Hours per day over \(summary.range.rawValue), busiest \(detail(busiest))"
    }
}

/// Prompts by local hour, the late ones in the agents' color.
struct YouHoursOfDayChart: View {
    let summary: YouSummary

    var body: some View {
        UsageCard(title: "When you prompt") {
            Chart {
                ForEach(Array(summary.hours.enumerated()), id: \.offset) { hour, prompts in
                    // Hours as categories, so each gets an even slot.
                    BarMark(x: .value("Hour", String(hour)), y: .value("Prompts", prompts), width: .ratio(0.75))
                        .foregroundStyle(YouSummary.isLate(hour: hour) ? YouColors.agents : YouColors.you)
                }
            }
            .chartXScale(domain: (0..<24).map(String.init))
            .chartXAxis {
                AxisMarks { value in
                    if let hour = value.as(String.self), ["0", "6", "12", "18", "23"].contains(hour) {
                        AxisValueLabel()
                    }
                }
            }
            .chartYAxis(.hidden)
            .frame(height: 120)
            .accessibilityLabel(accessibilityText)
            if let night = nightPercent {
                Text("\(night)% between 10 pm and 5 am")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
    }

    /// Whole percent of prompts sent late, rounded down as the desktop does.
    private var nightPercent: Int? {
        summary.nightShare.map { Int(($0 * 100).rounded(.down)) }
    }

    private var accessibilityText: String {
        guard let peak = summary.hours.indices.max(by: { summary.hours[$0] < summary.hours[$1] }),
              summary.hours[peak] > 0 else { return "No prompts in this range" }
        return "Prompts by hour, most at \(peak):00"
    }
}

/// One square per day, a column per week starting Monday, stronger for
/// more prompts. A year scrolls sideways and opens on its latest weeks.
struct YouEveryDayCard: View {
    let summary: YouSummary

    private static let side: CGFloat = 11
    private static let gap: CGFloat = 3

    var body: some View {
        let cells = self.cells
        let columns = (cells.count + 6) / 7
        let width = CGFloat(columns) * (Self.side + Self.gap) - Self.gap
        let height = 7 * (Self.side + Self.gap) - Self.gap
        UsageCard(title: "Every day") {
            ScrollView(.horizontal, showsIndicators: false) {
                grid(cells, peak: summary.peakDayPrompts)
                    .frame(width: width, height: height)
            }
            .defaultScrollAnchor(.trailing)
            .accessibilityLabel("\(summary.totals.activeDays) active days of \(summary.days.count)")
        }
    }

    /// Blank cells before the first day so it lands on its weekday, then
    /// each day's prompts.
    private var cells: [Int64?] {
        guard let first = summary.days.first else { return [] }
        // The weekday under the summary's own offset, not the phone's zone.
        let lead = summary.weekdayRow(first.at)
        return Array(repeating: nil, count: lead) + summary.days.map(\.prompts)
    }

    private func grid(_ cells: [Int64?], peak: Int64) -> some View {
        let empty = Color(.tertiarySystemFill)
        let filled = YouColors.agents
        return Canvas { context, _ in
            for (index, cell) in cells.enumerated() {
                guard let prompts = cell else { continue }
                let rect = CGRect(
                    x: CGFloat(index / 7) * (Self.side + Self.gap),
                    y: CGFloat(index % 7) * (Self.side + Self.gap),
                    width: Self.side,
                    height: Self.side
                )
                let path = Path(roundedRect: rect, cornerRadius: 2)
                if prompts == 0 {
                    context.fill(path, with: .color(empty))
                } else {
                    let level = min(max(Double(prompts) / Double(peak), 0.2), 1)
                    context.fill(path, with: .color(filled.opacity(level)))
                }
            }
        }
    }
}
