import SheprdRemoteCore
import SwiftUI

/// The top of the account sheet, what a half-height sheet shows: who and
/// which computers, the actions and switches used often, and every
/// account's plan limit, the closest to running out first. Every setting
/// follows in the same list.
struct AccountQuickSections: View {
    var body: some View {
        Section {
            AccountHeader()
            ComputerStrip()
        }
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        Section {
            QuickTiles()
        }
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
        TightestLimits()
    }
}

/// The avatar, who it is, how the computers stand, and Pair. When the
/// avatar's exclamation mark shows, the line under the name says why, and
/// a tap on either opens Computers, where each says what it needs.
private struct AccountHeader: View {
    @Environment(AppModel.self) private var model
    @Environment(AccountState.self) private var account: AccountState?
    @Environment(WindowState.self) private var window: WindowState?

    var body: some View {
        let connections = model.fleet.signals.connections
        let entries = connections.map { AccountLink.Entry(status: $0.presentedStatus, needsUpdate: $0.needsUpdate) }
        let link = AccountLink(entries)
        let trouble = AccountSummary.troubleLine(entries)
        let face = account?.face ?? .unnamed
        HStack(spacing: Tokens.Space.l) {
            Button {
                model.agents.settingsPath.append(.computers)
            } label: {
                HStack(spacing: Tokens.Space.l) {
                    AccountAvatar(face: face, link: link, size: 52)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: face.login ?? String(localized: "Your computers"))
                            .font(.title3.weight(.semibold))
                            .lineLimit(1)
                        status(paired: connections.count, online: connections.count(where: \.isOnline), trouble: trouble)
                            .font(.subheadline)
                            .monospacedDigit()
                            .lineLimit(1)
                    }
                }
                .contentShape(.rect)
            }
            // Its own style, as a plain button in a list row fires at a
            // tap on any button of the row.
            .buttonStyle(.borderless)
            .foregroundStyle(.primary)
            .accessibilityElement(children: .combine)
            .accessibilityValue(link?.label ?? "")
            .accessibilityHint("Opens Computers")
            .accessibilityIdentifier("accountHeader")
            Spacer(minLength: 0)
            Button("Pair a Computer", systemImage: "qrcode.viewfinder") { window?.pairing = true }
                .glassCircle()
            Button("Close", systemImage: "xmark") { window?.account = false }
                .glassCircle()
        }
        .padding(.top, Tokens.Space.xl)
    }

    /// "12 paired · 9 online", or what needs a look in the dot's color:
    /// "12 paired · 1 unpaired ›".
    private func status(paired: Int, online: Int, trouble: String?) -> Text {
        guard let trouble else {
            return Text(AccountSummary.pairedLine(paired: paired, online: online)).foregroundStyle(.secondary)
        }
        let problem = Text("\(trouble) \(Image(systemName: "chevron.forward"))").foregroundStyle(Tokens.Tone.held)
        return Text("\(paired) paired · \(problem)").foregroundStyle(.secondary)
    }
}

/// Each paired computer, its status, and what its agents do; a tap opens
/// its page in the sheet.
private struct ComputerStrip: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let machines = model.fleet.machines
        if !machines.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: Tokens.Space.m) {
                    ForEach(machines) { machine in
                        NavigationLink {
                            ComputerScreen(device: machine.id).makesRoomForConnectionToast().raisesSheet()
                        } label: {
                            ComputerChip(
                                name: model.displayName(machine.computer),
                                line: AccountSummary.computerLine(status: machine.presentedStatus, needsUpdate: machine.needsUpdate, home: machine.home),
                                link: AccountLink([.init(status: machine.presentedStatus, needsUpdate: machine.needsUpdate)]) ?? .connecting
                            )
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .scrollClipDisabled()
            .padding(.vertical, Tokens.Space.m)
        }
    }
}

private struct ComputerChip: View {
    var name: String
    var line: String
    var link: AccountLink

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: Tokens.Space.s) {
                Circle().fill(color).frame(width: Tokens.Size.unreadDot, height: Tokens.Size.unreadDot)
                Text(verbatim: name).font(.subheadline.weight(.semibold)).lineLimit(1)
            }
            Text(verbatim: line).font(.caption).foregroundStyle(.secondary).lineLimit(1).monospacedDigit()
        }
        .padding(.horizontal, Tokens.Space.l)
        .padding(.vertical, Tokens.Space.m)
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.sm, style: .continuous))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(name)
        .accessibilityValue(line)
        .accessibilityHint("Opens the computer's page")
    }

    private var color: Color {
        switch link {
        case .connected: Tokens.Status.idle
        case .connecting, .offline: Tokens.Status.unknown
        case .attention: Tokens.Tone.held
        }
    }
}

/// The quick tiles: Mark All Read (Undo while the sheet stays open),
/// Reconnect, Speak Results, and Appearance.
private struct QuickTiles: View {
    @Environment(AppModel.self) private var model
    @AppStorage(VoiceSettings.speaksKey) private var voiceSpeaks = true
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system
    /// What Mark All Read marked, for its Undo.
    @State private var marked: [PaneKey]?
    @State private var reconnecting = false

    var body: some View {
        let connections = model.fleet.signals.connections
        let online = connections.count(where: \.isOnline)
        Grid(horizontalSpacing: Tokens.Space.m, verticalSpacing: Tokens.Space.m) {
            GridRow {
                if let marked {
                    QuickTile(title: "Undo", value: "\(marked.count) marked read", symbol: "arrow.uturn.backward") {
                        model.setRead(false, marked)
                        self.marked = nil
                    }
                } else {
                    UnreadTile { keys in
                        model.setRead(true, keys)
                        marked = keys
                    }
                }
                QuickTile(title: "Reconnect", value: "\(online) of \(connections.count) online",
                          symbol: "arrow.clockwise", busy: reconnecting) {
                    reconnecting = true
                    model.fleet.networkChanged()
                }
                .disabled(connections.isEmpty)
                .task(id: reconnecting) {
                    // Spins a moment, so the tap shows at once; the count
                    // beside it follows the computers as they answer.
                    guard reconnecting else { return }
                    try? await Task.sleep(for: .seconds(3))
                    reconnecting = false
                }
            }
            GridRow {
                QuickTile(title: "Speak Results", value: voiceSpeaks ? "On" : "Off", symbol: "speaker.wave.2.fill", on: voiceSpeaks) {
                    voiceSpeaks.toggle()
                }
                Menu {
                    Picker("Appearance", selection: $appearance) {
                        ForEach(AppAppearance.allCases) { Text($0.title).tag($0) }
                    }
                } label: {
                    QuickTile(title: "Appearance", value: appearance.title, symbol: "circle.lefthalf.filled") {}
                        .allowsHitTesting(false)
                }
                .tint(.primary)
                .accessibilityLabel("Appearance")
                .accessibilityValue(appearance.title)
            }
        }
        .padding(.vertical, Tokens.Space.xs)
    }
}

/// Mark All Read, counting the replies no one read on every computer. Its
/// own view, so only it redraws as agents report.
private struct UnreadTile: View {
    @Environment(AppModel.self) private var model
    var mark: ([PaneKey]) -> Void

    var body: some View {
        let unread = (model.fleet.chatItems.nested().map(HomeRow.chat) + model.fleet.agentTerminals.map(HomeRow.agent))
            .compactMap(\.readTarget).filter(\.unread).map(\.key)
        QuickTile(title: "Mark All Read", value: unread.isEmpty ? "All read" : "\(unread.count) unread", symbol: "envelope.open") {
            mark(unread)
        }
        .disabled(unread.isEmpty)
    }
}

/// Each account's tightest plan limit, the closest to running out first; a
/// tap opens Usage.
private struct TightestLimits: View {
    @Environment(AppModel.self) private var model
    private var cache: ProviderUsageCache { .shared }

    var body: some View {
        let snapshots = model.shownComputers.compactMap { cache.entries[$0.device]?.usage }
        let now = Date.now
        let limits = AccountSummary.tightest(snapshots, at: now)
        Group {
            if !limits.isEmpty {
                Section {
                    ForEach(limits) { limit in
                        NavigationLink(value: AgentSettingsPage.providers) {
                            LimitRow(reading: limit.reading, window: limit.window, now: now)
                        }
                    }
                }
            }
        }
        .task(id: cache.onlineKey(for: model)) {
            if cache.needsInitialLoad(for: model) { await cache.loadAll(model: model, forceRefresh: false) }
        }
    }
}

private struct LimitRow: View {
    var reading: ProviderReading
    var window: UsageWindow
    var now: Date

    var body: some View {
        let color = windowBarColor(severity: window.severity, overusing: window.isOverusing(at: now))
        HStack(spacing: Tokens.Space.l) {
            AgentIcon(agent: reading.id, size: Tokens.Size.agentIconMedium)
            VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                HStack(alignment: .firstTextBaseline) {
                    Text(verbatim: "\(reading.name) · \(window.label)").font(.subheadline.weight(.semibold)).lineLimit(1)
                    Spacer(minLength: Tokens.Space.m)
                    Text(AccountSummary.usageLine(window, at: now))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                UsageMeterBar(fillPercent: window.usedPercent, paceMarkerPercent: window.pace(at: now)?.expectedPercent, color: color)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(reading.name) \(window.label)")
        .accessibilityValue(AccountSummary.usageLine(window, at: now))
    }
}

private extension View {
    /// A header button: its symbol on a glass circle, at the tap target.
    /// Its own button style, as in a list row every plain button would
    /// fire at a tap on any of them.
    func glassCircle() -> some View {
        buttonStyle(.borderless)
            .labelStyle(.iconOnly)
            .font(.body.weight(.semibold))
            .foregroundStyle(.primary)
            .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
            .glassEffect(.regular.interactive(), in: .circle)
    }
}
