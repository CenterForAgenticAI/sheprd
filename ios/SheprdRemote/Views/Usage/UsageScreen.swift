import SheprdRemoteCore
import SwiftUI

/// Settings > Usage: what the agents on one computer, or on all of them,
/// spent over a range, by estimated cost or tokens, every computer's plan
/// limits under Limits, and the person's own prompts and hours under You.
/// Each computer is read on its own; a summary already read shows at once,
/// and the last one stays, dimmed, while another is read.
struct UsageScreen: View {
    enum Tab: String, CaseIterable, Identifiable {
        case cost = "Cost"
        case tokens = "Tokens"
        case limits = "Limits"
        case you = "You"

        var id: String { rawValue }

        var metric: UsageMetric? {
            switch self {
            case .cost: .cost
            case .tokens: .tokens
            case .limits, .you: nil
            }
        }
    }

    @Environment(AppModel.self) private var model
    @State private var tab: Tab = Self.launchTab
    @State private var range: UsageSummary.Range = .month
    /// The You page's range; it reaches a year, which Cost and Tokens don't.
    @State private var youRange: YouSummary.Range = .month
    /// The picked computer; nil follows the first online one.
    @State private var device: String?
    /// Whether every computer is added up instead of one picked.
    @State private var allComputers = Self.launchAll
    /// The picked machine's host id; nil for all of them.
    @State private var host: String?
    /// The last summary shown, kept while another is read.
    @State private var shown: (key: UsageSummaryStore.Key, summary: UsageSummary)?

    private var store: UsageSummaryStore { UsageSummaryStore.shared }
    private var limits: ProviderUsageCache { ProviderUsageCache.shared }
    private var you: YouSummaryStore { YouSummaryStore.shared }

    var body: some View {
        Group {
            switch tab {
            case .limits:
                ProvidersLimitsList { controls.padding(.bottom, 4) }
            case .you:
                UsageYouPage(computer: selectedComputer, range: youRange) { controls }
            case .cost, .tokens:
                summaryScroll
            }
        }
        .navigationTitle("Usage")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // On every tab: shares the You card of the picked computer.
            ToolbarItem(placement: .topBarTrailing) {
                YouShareButton(computer: selectedComputer, range: youRange)
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button {
                    Task { await refresh() }
                } label: {
                    if busy {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "arrow.clockwise")
                    }
                }
                .disabled(busy || model.shownComputers.isEmpty)
                .accessibilityLabel("Refresh usage")
            }
        }
        .task(id: limits.onlineKey(for: model)) {
            if limits.needsInitialLoad(for: model) {
                await limits.loadAll(model: model, forceRefresh: false)
            }
        }
    }

    // MARK: Cost and Tokens

    private var summaryScroll: some View {
        TimelineView(.everyMinute) { context in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    controls
                    if combining, let metric = tab.metric {
                        combinedContent(metric: metric)
                    } else if machineAcross, selectedComputer == nil {
                        ownerlessMachine
                    } else if let computer = selectedComputer, let metric = tab.metric {
                        if !allComputers, let usage = limits.entries[computer.device]?.usage, usage.enabled {
                            UsageLimitsStrip(usage: usage, now: context.date) { tab = .limits }
                        }
                        summaryContent(computer, metric: metric)
                    } else {
                        ContentUnavailableView(
                            "No Computers Paired",
                            systemImage: "desktopcomputer",
                            description: Text("Pair a computer to see what its agents use.")
                        )
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 24)
            }
            .background(Color(.systemGroupedBackground))
            .refreshable { await refresh() }
        }
        // Runs on every visit and when the computer comes online, so a read
        // that failed while it was connecting, or one gone stale, is redone.
        .task(id: fetchTrigger) {
            guard let trigger = fetchTrigger, trigger.online else { return }
            if store.needsRead(trigger.key) {
                await store.load(trigger.key, model: model)
            }
        }
        .task(id: combinedTrigger) {
            guard let trigger = combinedTrigger else { return }
            await store.loadCombined(
                trigger.range, devices: trigger.devices, online: trigger.online,
                parts: trigger.parts, model: model, force: false
            )
        }
        .onChange(of: key.flatMap { store.entries[$0]?.summary }, initial: true) { _, summary in
            if let key, let summary { shown = (key, summary) }
        }
    }

    @ViewBuilder
    private func summaryContent(_ computer: Computer, metric: UsageMetric) -> some View {
        let entry = key.flatMap { store.entries[$0] }
        if store.tooOld.contains(computer.device), entry?.summary == nil {
            message("Update Sheprd on this computer to see token usage.", symbol: "arrow.down.circle")
        } else if let summary = displayed {
            let stale = entry?.summary == nil
            summarySections(summary, metric: metric)
                .opacity(stale ? 0.45 : 1)
                .animation(.easeOut(duration: 0.15), value: stale)
                .overlay(alignment: .top) {
                    if stale, entry?.loading == true { ProgressView().padding(.top, 40) }
                }
            if let error = entry?.error, !stale {
                message("Refresh failed: \(error)", symbol: "exclamationmark.triangle.fill")
            }
        } else if let error = entry?.error {
            message(error, symbol: "exclamationmark.triangle.fill")
        } else if !ProviderUsageCache.isOnline(computer, in: model) {
            message("Token usage shows when \(model.displayName(computer)) is back online.", symbol: "wifi.slash")
        } else {
            UsageCard {
                HStack {
                    Spacer()
                    ProgressView("Reading usage…").font(.footnote)
                    Spacer()
                }
                .frame(height: 160)
            }
        }
    }

    @ViewBuilder
    private func combinedContent(metric: UsageMetric) -> some View {
        let devices = model.shownComputers.map(\.device)
        let combined = store.combined(range, devices: devices)
        let loading = store.combinedLoading(range, devices: devices)
        if let summary = combined.summary {
            if combined.counted < devices.count, !loading {
                message(
                    "Counting \(combined.counted) of \(devices.count) computers; the others are offline, out of date, or could not be read.",
                    symbol: "exclamationmark.triangle.fill"
                )
            }
            summarySections(summary, metric: metric)
            if combined.approximate {
                message(
                    "Each computer lists only its top 24 agents, models, and projects, so those lists may miss some across computers.",
                    symbol: "info.circle"
                )
            }
        } else if let trigger = combinedTrigger, !store.combinedSettled(range, online: trigger.online) || loading {
            readingCard("Reading usage on \(devices.count) computers…")
        } else if combinedTrigger == nil {
            message("Token usage shows when a computer is back online.", symbol: "wifi.slash")
        } else {
            message("No computer could be read. Pull to refresh.", symbol: "exclamationmark.triangle.fill")
        }
    }

    /// A machine picked across all computers that no computer's summary of
    /// this range lists yet: still reading, idle in the range, or unreadable.
    @ViewBuilder
    private var ownerlessMachine: some View {
        let devices = model.shownComputers.map(\.device)
        if let trigger = combinedTrigger {
            if !store.combinedSettled(range, online: trigger.online) || store.combinedLoading(range, devices: devices) {
                readingCard("Finding which computer counts this machine…")
            } else if devices.allSatisfy({
                store.entries[UsageSummaryStore.Key(device: $0, range: range, host: nil)]?.summary != nil
            }) {
                message("No token usage on this machine in the last \(range.rawValue).", symbol: "chart.bar")
            } else if trigger.online.contains(where: {
                store.entries[UsageSummaryStore.Key(device: $0, range: range, host: nil)]?.summary != nil
            }) {
                message(
                    "This machine's usage is unknown: no computer read lists it, and others are offline or could not be read.",
                    symbol: "exclamationmark.triangle.fill"
                )
            } else {
                message("No computer could be read. Pull to refresh.", symbol: "exclamationmark.triangle.fill")
            }
        } else {
            message("Token usage shows when a computer is back online.", symbol: "wifi.slash")
        }
    }

    private func readingCard(_ text: String) -> some View {
        UsageCard {
            HStack {
                Spacer()
                ProgressView(text).font(.footnote)
                Spacer()
            }
            .frame(height: 160)
        }
    }

    @ViewBuilder
    private func summarySections(_ summary: UsageSummary, metric: UsageMetric) -> some View {
        UsageHeadline(summary: summary, metric: metric)
        if summary.totals.processed == 0, summary.series.allSatisfy(\.agents.isEmpty) {
            message("No token usage in the last \(summary.range.rawValue).", symbol: "chart.bar")
        } else {
            UsageSeriesChart(summary: summary, metric: metric)
            if !summary.agents.isEmpty {
                UsageAgentsCard(summary: summary, metric: metric)
            }
            UsageTotalsGrid(summary: summary)
            if summary.totals.cost.total > 0 {
                UsageCostByType(totals: summary.totals)
            }
            if !summary.models.isEmpty {
                UsageSharesCard(title: "Models", shares: Array(summary.models.prefix(5)), metric: metric, showsAgent: true)
            }
            if !summary.hosts.isEmpty {
                UsageSharesCard(title: "Machines", shares: Array(summary.hosts.prefix(8)), metric: metric)
            }
            if !summary.projects.isEmpty {
                UsageSharesCard(title: "Projects", shares: Array(summary.projects.prefix(8)), metric: metric)
            }
            if !summary.sessions.isEmpty {
                UsageSessionsCard(sessions: Array(summary.sessions.prefix(8)))
            }
        }
        Text("Cost is estimated at API prices from each reply's model and token types; plans don't bill this way.")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
    }

    private func message(_ text: String, symbol: String) -> some View {
        UsageCard {
            Label(text, systemImage: symbol)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    // MARK: Controls

    private var controls: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker("View", selection: $tab) {
                ForEach(Tab.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            if tab == .you {
                Picker("Range", selection: $youRange) {
                    ForEach(YouSummary.Range.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                sourcePickers
            } else if tab != .limits {
                Picker("Range", selection: $range) {
                    ForEach(UsageSummary.Range.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                sourcePickers
            }
        }
        .padding(.top, 8)
    }

    @ViewBuilder
    private var sourcePickers: some View {
        let computers = model.shownComputers
        // You counts the person, not a machine, so it has no machine filter.
        let machines = tab == .you
            ? []
            : allComputers
                ? store.allMachines(of: computers.map(\.device))
                : selectedComputer.flatMap { store.machines[$0.device] } ?? displayed?.machines ?? []
        if computers.count > 1 || machines.count > 1 {
            HStack(spacing: 8) {
                if computers.count > 1 {
                    Menu {
                        Picker("Computer", selection: computerBinding) {
                            // You reads one computer's history, which already
                            // holds the machines it connects to.
                            if tab != .you {
                                Text("All computers").tag(Self.allTag)
                            }
                            ForEach(computers) { computer in
                                Text(model.displayName(computer)).tag(computer.device)
                            }
                        }
                    } label: {
                        pickerLabel(
                            showsAll ? "All computers" : selectedComputer.map(model.displayName) ?? "Computer",
                            symbol: "desktopcomputer"
                        )
                    }
                }
                if machines.count > 1 {
                    Menu {
                        Picker("Machine", selection: $host) {
                            Text("All machines").tag(String?.none)
                            ForEach(machines) { machine in
                                Text(machine.label).tag(String?.some(machine.id))
                            }
                        }
                    } label: {
                        pickerLabel(machines.first { $0.id == host }?.label ?? "All machines", symbol: "server.rack")
                    }
                }
                Spacer(minLength: 0)
            }
        }
    }

    private func pickerLabel(_ text: String, symbol: String) -> some View {
        HStack(spacing: 5) {
            Image(systemName: symbol).font(.caption)
            Text(text).lineLimit(1)
            Image(systemName: "chevron.up.chevron.down").font(.caption2)
        }
        .font(.subheadline)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(Color(.secondarySystemGroupedBackground), in: Capsule())
    }

    /// Whether the computer picker reads "All computers"; You always names one.
    private var showsAll: Bool {
        allComputers && tab != .you
    }

    /// The computer picker's tag for all of them; no device id is empty.
    private static let allTag = ""

    private var computerBinding: Binding<String> {
        Binding {
            showsAll ? Self.allTag : selectedComputer?.device ?? Self.allTag
        } set: { picked in
            if picked == Self.allTag {
                guard !allComputers else { return }
                allComputers = true
            } else {
                guard allComputers || picked != selectedComputer?.device else { return }
                allComputers = false
                device = picked
            }
            host = nil
        }
    }

    // MARK: State

    /// Whether the all-computers sum shows: all of them, no machine picked.
    private var combining: Bool {
        allComputers && host == nil && model.shownComputers.count > 1
    }

    /// Whether one machine is picked among all computers' machines.
    private var machineAcross: Bool {
        allComputers && host != nil && model.shownComputers.count > 1
    }

    /// The one computer read: the picked one, or, with all of them and a
    /// machine picked, the computer that counts that machine in this range,
    /// nil until the computers' summaries of the range are read.
    private var selectedComputer: Computer? {
        let computers = model.shownComputers
        if machineAcross, let host {
            let owner = store.owner(of: host, range: range, devices: computers.map(\.device))
            return computers.first { $0.device == owner }
        }
        if let device, let picked = computers.first(where: { $0.device == device }) { return picked }
        return computers.first { ProviderUsageCache.isOnline($0, in: model) } ?? computers.first
    }

    private var key: UsageSummaryStore.Key? {
        if combining { return nil }
        return selectedComputer.map { UsageSummaryStore.Key(device: $0.device, range: range, host: host) }
    }

    /// What reading the summary depends on: what to read, and whether the
    /// computer can answer.
    private struct FetchTrigger: Hashable {
        var key: UsageSummaryStore.Key
        var online: Bool
    }

    /// What reading across all computers depends on: the range, which
    /// computers can answer, and whether the sum, not one machine, shows.
    private struct CombinedTrigger: Hashable {
        var range: UsageSummary.Range
        var devices: [String]
        var online: [String]
        var parts: Bool
    }

    /// Set whenever all computers are picked: the sum needs every
    /// computer's summary, and one machine needs them to find its owner.
    private var combinedTrigger: CombinedTrigger? {
        guard combining || machineAcross else { return nil }
        let computers = model.shownComputers
        let online = computers.filter { ProviderUsageCache.isOnline($0, in: model) }.map(\.device)
        guard !online.isEmpty else { return nil }
        return CombinedTrigger(range: range, devices: computers.map(\.device), online: online, parts: combining)
    }

    private var fetchTrigger: FetchTrigger? {
        guard let key, let computer = selectedComputer else { return nil }
        return FetchTrigger(key: key, online: ProviderUsageCache.isOnline(computer, in: model))
    }

    /// The summary to draw: the current one, else the last one of the same
    /// computer while the current one is read.
    private var displayed: UsageSummary? {
        guard let key else { return nil }
        if let summary = store.entries[key]?.summary { return summary }
        guard let shown, shown.key.device == key.device else { return nil }
        return shown.summary
    }

    private var youKey: YouSummaryStore.Key? {
        selectedComputer.map { YouSummaryStore.Key(device: $0.device, range: youRange) }
    }

    private var busy: Bool {
        if tab == .limits { return limits.refreshing }
        if tab == .you { return youKey.flatMap { you.entries[$0]?.loading } ?? false }
        if combining || machineAcross, store.combinedLoading(range, devices: model.shownComputers.map(\.device)) {
            return true
        }
        return key.flatMap { store.entries[$0]?.loading } ?? false
    }

    private func refresh() async {
        if tab == .limits {
            await limits.loadAll(model: model, forceRefresh: true)
            return
        }
        if tab == .you {
            if let youKey { await you.load(youKey, model: model) }
            return
        }
        async let plans: Void = limits.loadAll(model: model, forceRefresh: false)
        if let trigger = combinedTrigger {
            await store.loadCombined(
                trigger.range, devices: trigger.devices, online: trigger.online,
                parts: trigger.parts, model: model, force: true
            )
        }
        if let key { await store.load(key, model: model) }
        await plans
    }

    /// `-usageTab limits|cost|tokens|you` opens that view, for screenshots.
    private static var launchTab: Tab {
        #if DEBUG
        if let raw = UserDefaults.standard.string(forKey: "usageTab"),
           let tab = Tab.allCases.first(where: { $0.rawValue.lowercased() == raw.lowercased() }) {
            return tab
        }
        #endif
        return .cost
    }

    /// `-usageAll YES` opens on all computers, for screenshots.
    private static var launchAll: Bool {
        #if DEBUG
        return UserDefaults.standard.bool(forKey: "usageAll")
        #else
        return false
        #endif
    }
}
