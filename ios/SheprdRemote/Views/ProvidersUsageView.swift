import SheprdRemoteCore
import SwiftUI

/// Per-computer cached provider usage shared between Settings' summary row and
/// the LLM Providers screen so returning to Settings keeps the latest numbers.
@MainActor
@Observable
final class ProviderUsageCache {
    static let shared = ProviderUsageCache()

    struct Entry: Equatable {
        var usage: ProviderUsage?
        var tooOld = false
        var error: String?
        var loading = false
    }

    var entries: [String: Entry] = [:]
    var refreshing = false

    func summary(for computers: [Computer], at now: Date = .now) -> ProviderUsageSummary {
        let snapshots = computers.compactMap { entries[$0.device]?.usage }
        return ProviderUsageSummary(snapshots: snapshots, at: now)
    }

    func onlineKey(for model: AppModel) -> String {
        model.shownComputers.map { computer in
            "\(computer.device):\(Self.isOnline(computer, in: model))"
        }.joined(separator: ",")
    }

    func needsInitialLoad(for model: AppModel) -> Bool {
        model.shownComputers.contains { computer in
            guard Self.isOnline(computer, in: model) else { return false }
            let entry = entries[computer.device]
            return entry?.usage == nil && entry?.tooOld != true && entry?.error == nil
        }
    }

    static func isOnline(_ computer: Computer, in model: AppModel) -> Bool {
        if DemoFleet.owns(computer.device) { return true }
        let machine = model.fleet.machines.first { $0.id == computer.device }
        if case .online = machine?.status { return true }
        return false
    }

    func loadAll(model: AppModel, forceRefresh: Bool) async {
        guard !refreshing else { return }
        refreshing = true
        defer { refreshing = false }

        let computers = model.shownComputers
        let onlineIDs = Set(computers.compactMap { computer -> String? in
            if DemoFleet.owns(computer.device) { return computer.device }
            let machine = model.fleet.machines.first { $0.id == computer.device }
            if case .online = machine?.status { return computer.device }
            return nil
        })

        for device in onlineIDs {
            var entry = entries[device] ?? Entry()
            entry.loading = true
            entry.error = nil
            entries[device] = entry
        }

        await fetchMany(devices: Array(onlineIDs), model: model, forceRefresh: forceRefresh)

        // When desktop is refreshing in the background, poll briefly until busy clears.
        guard forceRefresh else { return }
        let busyDevices = onlineIDs.filter { entries[$0]?.usage?.busy == true }
        guard !busyDevices.isEmpty else { return }
        for _ in 0..<5 {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            let stillBusy = busyDevices.filter { entries[$0]?.usage?.busy == true }
            if stillBusy.isEmpty { break }
            await fetchMany(devices: Array(stillBusy), model: model, forceRefresh: false)
        }
    }

    private func fetchMany(devices: [String], model: AppModel, forceRefresh: Bool) async {
        let tasks = devices.map { device in
            Task {
                await self.fetch(device: device, model: model, forceRefresh: forceRefresh)
            }
        }
        for task in tasks {
            let (device, entry) = await task.value
            entries[device] = entry
        }
    }

    private func fetch(device: String, model: AppModel, forceRefresh: Bool) async -> (String, Entry) {
        var entry = entries[device] ?? Entry()
        entry.loading = false
        if DemoFleet.owns(device) {
            entry.usage = DemoData.providerUsage(of: device)
            entry.tooOld = false
            entry.error = nil
            return (device, entry)
        }
        do {
            let fetched: ProviderUsage = try await model.fleet.call(device) { client, token in
                if forceRefresh {
                    try await client.refreshProviderUsage(bearer: token)
                } else {
                    try await client.providerUsage(bearer: token)
                }
            }
            entry.usage = fetched
            entry.tooOld = false
            entry.error = nil
        } catch RemoteError.status(404, _) {
            entry.tooOld = true
            entry.error = nil
        } catch {
            entry.error = error.localizedDescription
        }
        return (device, entry)
    }
}

/// Settings hub row leading to Settings > LLM Providers, showing connected or
/// overusing counts once read.
struct ProvidersSettingsRow: View {
    @Environment(AppModel.self) private var model
    private var cache: ProviderUsageCache { ProviderUsageCache.shared }

    var body: some View {
        let computers = model.shownComputers
        let summary = cache.summary(for: computers)
        NavigationLink(value: AgentSettingsPage.providers) {
            LabeledContent {
                if let value = summary.settingsValue {
                    Text(verbatim: value)
                        .foregroundStyle(summary.overusing > 0 ? Color.orange : Color.secondary)
                }
            } label: {
                Label {
                    Text("LLM Providers")
                } icon: {
                    SettingsIcon(symbol: "gauge.with.dots.needle.67percent", color: .purple)
                }
            }
        }
        .task(id: cache.onlineKey(for: model)) {
            if cache.needsInitialLoad(for: model) {
                await cache.loadAll(model: model, forceRefresh: false)
            }
        }
    }
}

/// Settings > LLM Providers: shows connected AI providers across paired
/// computers with daily, weekly, session, and model limit windows, pace ticks,
/// balances, and clear overusing indicators matching the desktop Usage view.
struct ProvidersUsageView: View {
    private enum Filter: String, CaseIterable, Identifiable {
        case all = "All"
        case overusing = "Overusing"
        var id: String { rawValue }
    }

    @Environment(AppModel.self) private var model
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var filter: Filter = .all
    private var cache: ProviderUsageCache { ProviderUsageCache.shared }

    var body: some View {
        TimelineView(.everyMinute) { context in
            let now = context.date
            let computers = model.shownComputers
            let summary = cache.summary(for: computers, at: now)
            List {
                if computers.isEmpty {
                    Section {
                        ContentUnavailableView(
                            "No Computers Paired",
                            systemImage: "desktopcomputer",
                            description: Text("Pair a computer to see its connected LLM providers and plan usage.")
                        )
                        .listRowBackground(Color.clear)
                    }
                } else {
                    if summary.connected > 0 {
                        Section {
                            summaryChips(summary)
                                .listRowInsets(EdgeInsets(top: 2, leading: 0, bottom: 2, trailing: 0))
                                .listRowBackground(Color.clear)
                        }
                        if (summary.overusing > 0 && summary.connected > summary.overusing) || filter == .overusing {
                            Section {
                                Picker("Filter", selection: $filter) {
                                    ForEach(Filter.allCases) { option in
                                        Text(option.rawValue).tag(option)
                                    }
                                }
                                .pickerStyle(.segmented)
                                .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
                                .listRowBackground(Color.clear)
                            }
                        }
                    }

                    ForEach(computers) { computer in
                        computerSection(computer, totalComputers: computers.count, now: now)
                    }
                }
            }
            .refreshable {
                await cache.loadAll(model: model, forceRefresh: true)
            }
            .navigationTitle("LLM Providers")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        Task { await cache.loadAll(model: model, forceRefresh: true) }
                    } label: {
                        if cache.refreshing {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "arrow.clockwise")
                        }
                    }
                    .disabled(cache.refreshing || computers.isEmpty)
                    .accessibilityLabel("Refresh provider usage")
                }
            }
            .task(id: onlineKey) {
                await cache.loadAll(model: model, forceRefresh: false)
            }
            .onChange(of: summary.overusing) { _, count in
                if count == 0 && filter == .overusing {
                    filter = .all
                }
            }
        }
    }

    private var onlineKey: String {
        cache.onlineKey(for: model)
    }

    private func isOnline(_ computer: Computer) -> Bool {
        ProviderUsageCache.isOnline(computer, in: model)
    }

    @ViewBuilder
    private func summaryChips(_ summary: ProviderUsageSummary) -> some View {
        let chips = Group {
            UsageSummaryChip(
                dot: .green,
                value: "\(summary.connected)",
                label: "Connected",
                valueColor: .primary
            )
            UsageSummaryChip(
                dot: summary.overusing > 0 ? .orange : .secondary.opacity(0.45),
                value: "\(summary.overusing)",
                label: "Overusing",
                valueColor: summary.overusing > 0 ? .orange : .primary
            )
            let highest = summary.highestUsedPercent
            let highSeverity = highest.map { UsageSeverity(usedPercent: Double($0)) } ?? .normal
            UsageSummaryChip(
                dot: severityColor(highSeverity),
                value: highest.map { "\($0)%" } ?? "—",
                label: "Highest",
                valueColor: highSeverity == .normal ? .primary : severityColor(highSeverity)
            )
        }
        if dynamicTypeSize.isAccessibilitySize {
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) {
                chips
            }
        } else {
            HStack(spacing: 8) {
                chips
            }
        }
    }

    @ViewBuilder
    private func computerSection(_ computer: Computer, totalComputers: Int, now: Date) -> some View {
        let entry = cache.entries[computer.device]
        let online = isOnline(computer)
        let computerName = model.displayName(computer)

        Section {
            if let entry, entry.tooOld {
                Text("Update Sheprd on \(computerName) to see its LLM provider usage.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            } else if let usage = entry?.usage {
                if let refreshError = entry?.error {
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.triangle.fill")
                        Text("Refresh failed: \(refreshError)")
                    }
                    .font(.footnote)
                    .foregroundStyle(.orange)
                }
                if !usage.enabled {
                    Text("Plan usage is turned off on \(computerName). Turn on Usage in Sheprd Settings there.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else {
                    if let hostError = usage.error {
                        Text(hostError)
                            .font(.footnote)
                            .foregroundStyle(.orange)
                    }
                    let sorted = usage.sortedProviders(at: now)
                    let shown = filter == .overusing ? sorted.filter { $0.isOverusing(at: now) } : sorted
                    if shown.isEmpty {
                        Text(sorted.isEmpty
                            ? "No connected LLM providers found on \(computerName)."
                            : "No providers are currently overusing on \(computerName).")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(shown) { reading in
                            ProviderUsageCard(
                                reading: reading,
                                computerName: computerName,
                                now: now
                            )
                        }
                    }
                }
            } else if entry?.loading == true {
                HStack {
                    Spacer()
                    ProgressView("Reading providers…")
                        .font(.footnote)
                    Spacer()
                }
                .padding(.vertical, 12)
            } else if let error = entry?.error {
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(.orange)
            } else if !online {
                Text("Offline — provider usage shows when \(computerName) is back online.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            } else {
                Text("Pull to refresh to read connected providers on \(computerName).")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        } header: {
            if totalComputers > 1 {
                HStack {
                    Label(computerName, systemImage: computer.via == nil ? "laptopcomputer" : "server.rack")
                    Spacer()
                    if !online {
                        Text("Offline").foregroundStyle(.secondary)
                    } else if entry?.usage?.busy == true {
                        Text("Updating…").foregroundStyle(.secondary)
                    }
                }
            }
        } footer: {
            if let usage = entry?.usage {
                let updatedText = updatedLabel(usage.updatedDate, busy: usage.busy, now: now)
                if totalComputers == 1 {
                    Text("\(updatedText) · \(computerName)")
                } else {
                    Text(updatedText)
                }
            }
        }
    }

    private func updatedLabel(_ date: Date?, busy: Bool, now: Date) -> String {
        if busy { return "Updating…" }
        guard let date else { return "Not updated yet" }
        let elapsed = max(0, now.timeIntervalSince(date))
        if elapsed < 60 { return "Updated just now" }
        return "Updated \(UsageWindow.countdown(elapsed - elapsed.truncatingRemainder(dividingBy: 60))) ago"
    }
}

private struct UsageSummaryChip: View {
    let dot: Color
    let value: String
    let label: String
    let valueColor: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 5) {
                Circle().fill(dot).frame(width: 7, height: 7)
                Text(value)
                    .font(.headline.monospacedDigit())
                    .foregroundStyle(valueColor)
            }
            Text(label)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(value) \(label.lowercased())")
    }
}

private struct ProviderUsageCard: View {
    @Environment(\.openURL) private var openURL
    let reading: ProviderReading
    let computerName: String
    let now: Date

    var body: some View {
        let status = reading.status(at: now)
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(statusColor(status))
                            .frame(width: 8, height: 8)
                        Text(reading.name)
                            .font(.headline)
                    }
                    if let subtitle = accountSubtitle {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 8)
                statusPill(status)
            }

            if reading.accessNeeded {
                Label(
                    "Allow Keychain access for \(reading.name) in Sheprd on \(computerName) to read usage.",
                    systemImage: "lock.fill"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            if let error = reading.error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }

            ForEach(Array(reading.windows.enumerated()), id: \.offset) { _, window in
                UsageWindowRow(window: window, now: now)
            }

            if !reading.balances.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(reading.balances.enumerated()), id: \.offset) { _, balance in
                        UsageBalanceRow(balance: balance)
                    }
                }
            }

            if reading.dashboardURL != nil || reading.statusURL != nil {
                HStack(spacing: 16) {
                    if let urlString = reading.dashboardURL, let url = URL(string: urlString) {
                        Button {
                            openURL(url)
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "arrow.up.right.square")
                                Text("Dashboard")
                            }
                            .font(.caption)
                        }
                        .buttonStyle(.borderless)
                    }
                    if let urlString = reading.statusURL, let url = URL(string: urlString) {
                        Button {
                            openURL(url)
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "waveform.path.ecg")
                                Text("Status")
                            }
                            .font(.caption)
                        }
                        .buttonStyle(.borderless)
                    }
                }
                .padding(.top, 2)
            }
        }
        .padding(.vertical, 6)
    }

    private var accountSubtitle: String? {
        let parts = [reading.plan, reading.email].compactMap { value -> String? in
            guard let value, !value.isEmpty else { return nil }
            return value
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private func statusPill(_ status: ProviderHealthStatus) -> some View {
        let tint = statusColor(status)
        return Text(status.label)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(tint)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(tint.opacity(0.14), in: .capsule)
            .fixedSize()
    }
}

private struct UsageWindowRow: View {
    let window: UsageWindow
    let now: Date

    var body: some View {
        let pace = window.pace(at: now)
        let overusing = window.isOverusing(at: now)
        let barColor = windowBarColor(severity: window.severity, overusing: overusing)

        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(window.label)
                    .font(.subheadline.weight(.medium))
                Text("\(window.percentUsed)% used")
                    .font(.subheadline.weight(.semibold).monospacedDigit())
                    .foregroundStyle(barColor)
                Spacer(minLength: 4)
                if let left = window.resetsIn(at: now), left > 0 {
                    Text("Resets in \(UsageWindow.countdown(left))")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }

            UsageMeterBar(
                fillPercent: window.usedPercent,
                paceMarkerPercent: pace?.expectedPercent,
                color: barColor
            )

            HStack(spacing: 6) {
                if let pace {
                    Text(pace.describe(usedPercent: window.usedPercent))
                        .font(.caption)
                        .foregroundStyle(overusing ? barColor : .secondary)
                } else {
                    Text("\(window.percentLeft)% left")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                if pace != nil {
                    Text("\(window.percentLeft)% left")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct UsageBalanceRow: View {
    let balance: UsageBalance

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(balance.label)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Spacer()
                Text(balance.text)
                    .font(.subheadline.weight(.semibold).monospacedDigit())
            }
            if let remaining = balance.remainingPercent {
                let used = 100.0 - remaining
                let severity = UsageSeverity(usedPercent: used)
                UsageMeterBar(
                    fillPercent: remaining,
                    paceMarkerPercent: nil,
                    color: severityColor(severity)
                )
            }
        }
    }
}

/// Progress bar matching desktop's meter: shows filled usage percentage and an
/// optional vertical tick where an even spend across the window would be.
private struct UsageMeterBar: View {
    let fillPercent: Double
    let paceMarkerPercent: Double?
    let color: Color

    var body: some View {
        GeometryReader { geometry in
            let clampedFill = min(max(fillPercent, 0), 100) / 100.0
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(Color.secondary.opacity(0.2))
                    .frame(height: 6)
                Capsule()
                    .fill(color)
                    .frame(width: max(geometry.size.width * clampedFill, clampedFill > 0 ? 4 : 0), height: 6)
                if let marker = paceMarkerPercent {
                    let clampedMarker = min(max(marker, 0), 100) / 100.0
                    Rectangle()
                        .fill(Color.primary.opacity(0.85))
                        .frame(width: 2, height: 10)
                        .offset(x: max(0, min(geometry.size.width - 2, geometry.size.width * clampedMarker - 1)))
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 12)
    }
}

private func severityColor(_ severity: UsageSeverity) -> Color {
    switch severity {
    case .normal: .accentColor
    case .warning: .orange
    case .critical: .red
    }
}

private func windowBarColor(severity: UsageSeverity, overusing: Bool) -> Color {
    switch severity {
    case .critical: .red
    case .warning: .orange
    case .normal: overusing ? .orange : .accentColor
    }
}

private func statusColor(_ status: ProviderHealthStatus) -> Color {
    switch status {
    case .healthy: .green
    case .high: .orange
    case .overusing: .orange
    case .ranOut: .red
    case .keychainNeeded: .secondary
    case .error: .orange
    }
}
