import SheprdRemoteCore
import SwiftUI

/// A computer's busy CPU and memory peaks over 24 hours to 90 days, to tell
/// when it runs short: one bar per step, the busiest half hour in it.
/// Ranges already read show at once when picked again.
struct ComputerLoadHistorySection: View {
    @Environment(AppModel.self) private var model
    let device: String
    @State private var range: LoadHistory.Range = .day
    @State private var read: [LoadHistory.Range: LoadHistory] = [:]
    /// The computer has no history API.
    @State private var tooOld = false
    /// Why a range could not be read, while nothing of it was.
    @State private var problems: [LoadHistory.Range: String] = [:]

    private var machine: Fleet.Machine? { model.fleet.machines.first { $0.id == device } }
    private var online: Bool {
        if DemoFleet.owns(device) { return true }
        if case .online = machine?.status { return true }
        return false
    }

    var body: some View {
        if !tooOld, online || !read.isEmpty {
            Section {
                Picker("Range", selection: $range) {
                    ForEach(LoadHistory.Range.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .listRowSeparator(.hidden)
                if let history = read[range] {
                    LoadBars(label: "CPU", values: history.cpu, history: history)
                    LoadBars(label: "Memory", values: history.memory, history: history)
                } else if let problem = problems[range] {
                    Text(problem).font(.footnote).foregroundStyle(.secondary)
                } else if !online {
                    // Nothing asks while the computer is out of reach, so
                    // a spinner would never end.
                    Text("This range shows once the computer is back online.")
                        .font(.footnote).foregroundStyle(.secondary)
                } else {
                    HStack {
                        Spacer()
                        ProgressView()
                        Spacer()
                    }
                    .frame(height: 120)
                }
            } header: {
                Text("Usage")
            } footer: {
                if let history = read[range] {
                    Text("\(history.stepText), each its busiest half hour.")
                }
            }
            .task(id: "\(range.rawValue) \(online)") { await follow() }
        }
    }

    /// Reads the range now, then again every few minutes while it shows.
    private func follow() async {
        guard online else { return }
        while !Task.isCancelled {
            await refresh()
            try? await Task.sleep(for: .seconds(300))
        }
    }

    private func refresh() async {
        let range = range
        if DemoFleet.owns(device) {
            read[range] = DemoData.loadHistory(of: device, range: range)
            return
        }
        do {
            read[range] = try await model.fleet.call(device) { client, token in
                try await client.loadHistory(range, bearer: token)
            }
            problems[range] = nil
        } catch RemoteError.status(404, _) {
            tooOld = true
        } catch {
            // What was read stands; with nothing read, say why.
            if read[range] == nil { problems[range] = error.localizedDescription }
        }
    }
}

/// One measure's bars, oldest on the left, with its busiest share.
struct LoadBars: View {
    let label: String
    let values: [Int?]
    let history: LoadHistory

    var body: some View {
        let peak = LoadHistory.peak(values)
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text(label).font(.subheadline.weight(.semibold))
                Spacer()
                if let peak {
                    Text("Peak \(peak)%")
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(Self.color(peak))
                }
            }
            LoadBarStrip(values: values, compact: false)
                .frame(height: 56)
            HStack {
                Text(Self.since(history.start, stepMinutes: history.stepMinutes))
                Spacer()
                Text("Now")
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(peak.map { "\(label), busiest \($0) percent" } ?? "\(label), no samples")
    }

    /// Calm under 80%, orange to 90%, red above, as the load gauges are.
    static func color(_ percent: Int) -> Color {
        if percent >= 90 { return .red }
        if percent >= 80 { return .orange }
        return .accentColor
    }

    private static func since(_ start: Date, stepMinutes: Int) -> String {
        stepMinutes < 1440
            ? start.formatted(.dateTime.weekday(.abbreviated).hour().minute())
            : start.formatted(.dateTime.month(.abbreviated).day())
    }
}

/// Compact historical CPU and memory bar strips for one computer's row in
/// Settings > Computers, adapting to accessibility Dynamic Type sizes.
struct CompactLoadHistory: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let history: LoadHistory

    var body: some View {
        if dynamicTypeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 6) {
                CompactLoadBars(label: "CPU", values: history.cpu)
                CompactLoadBars(label: "MEM", values: history.memory)
            }
        } else {
            HStack(spacing: 12) {
                CompactLoadBars(label: "CPU", values: history.cpu)
                CompactLoadBars(label: "MEM", values: history.memory)
            }
        }
    }
}

private struct CompactLoadBars: View {
    let label: String
    let values: [Int?]

    var body: some View {
        let peak = LoadHistory.peak(values)
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer(minLength: 2)
                if let peak {
                    Text("Peak \(peak)%")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(LoadBars.color(peak))
                }
            }
            LoadBarStrip(values: values, compact: true)
                .frame(height: 22)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(peak.map { "\(label) history, busiest \($0) percent" } ?? "\(label) history, no samples")
    }
}

/// Vertical rounded bar strip for a `LoadHistory` series, oldest on the left.
struct LoadBarStrip: View {
    let values: [Int?]
    var compact: Bool

    var body: some View {
        GeometryReader { geometry in
            let count = values.count
            let maxGap: CGFloat = compact ? (count > 30 ? 1 : 1.5) : (count > 40 ? 1 : 2)
            let gaps = CGFloat(max(count - 1, 0))
            let gap = count > 1 && geometry.size.width < CGFloat(count) * (1 + maxGap)
                ? max((geometry.size.width - CGFloat(count)) / gaps, 0)
                : maxGap
            let width = count > 0
                ? max((geometry.size.width - gap * gaps) / CGFloat(count), 1)
                : 0
            HStack(alignment: .bottom, spacing: gap) {
                ForEach(Array(values.enumerated()), id: \.offset) { _, value in
                    RoundedRectangle(cornerRadius: min(width / 2, 2))
                        .fill(value.map { AnyShapeStyle(LoadBars.color($0)) } ?? AnyShapeStyle(.quaternary))
                        .frame(
                            width: width,
                            height: value.map { max(geometry.size.height * CGFloat(min(max($0, 0), 100)) / 100, 2) } ?? 2
                        )
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        }
    }
}
