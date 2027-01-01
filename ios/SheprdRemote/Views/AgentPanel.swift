import SheprdRemoteCore
import SwiftUI

/// The desktop chat rail on a phone, opened from the chat's header. What
/// needs the person comes first; then a line each for what runs beside the
/// conversation, the agent's plan, the files it changed, its pull requests,
/// and the panels agents put there, each opening a page. Lines stay away
/// when there is nothing to tell; nothing here guesses from the chat.
struct AgentPanel: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let key: PaneKey
    let store: ChatStore
    /// The pull request of the branch the workspace has out, as the
    /// computer's badge colors it.
    let branchPullRequest: Home.PullRequest?
    let workers: [Home.ChatRow]
    let openWorker: (Home.ChatRow) -> Void
    /// Activities a Stop was sent for, until they end or `stopWait`
    /// passes without them ending.
    @State private var stopping: Set<String> = []
    /// Why a Stop failed, on the page it was pressed on until that closes.
    @State private var problems: [PanelSection: String] = [:]
    @State private var path: [PanelPage] = []

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let transcript = store.transcript {
                    overview(transcript.withPullRequest(ownPage: branchPullRequest?.url))
                } else {
                    ProgressView()
                }
            }
            .navigationTitle("Activity")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { closeButton }
            .navigationDestination(for: PanelPage.self) { page($0).toolbar { closeButton } }
        }
        .onChange(of: store.transcript?.activities) { _, activities in
            stopping = stopping.filter { id in activities?.contains { $0.callId == id && $0.isRunning } ?? false }
        }
        .onChange(of: path) { _, path in problems = problems.filter { path.contains(.section($0.key)) } }
        #if DEBUG
        // The simulator loop's `-agentPanelPage plan|changed|...|PANEL`
        // opens that page.
        .task {
            guard let name = UserDefaults.standard.string(forKey: "agentPanelPage") else { return }
            if let section = PanelSection.allCases.first(where: { "\($0)" == name }) { path = [.section(section)] }
            else { path = [.panel("chat/\(name)")] }
        }
        #endif
    }

    private var closeButton: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Button { dismiss() } label: { Image(systemName: "xmark") }
                .accessibilityLabel("Close")
        }
    }

    private func overview(_ transcript: Transcript) -> some View {
        let sections = PanelSection.allCases.filter { $0.shows(in: transcript, workers: workers) }
        let panels = store.rail.listed
        return scroll {
            if let verdict = RailVerdict(rail: store.rail, branch: branchPullRequest) {
                RailVerdictCard(verdict: verdict) { path.append($0.panel.map(PanelPage.panel) ?? .section(.pullRequests)) }
            }
            if sections.isEmpty, panels.isEmpty {
                ContentUnavailableView(
                    "Nothing running",
                    systemImage: "list.bullet.clipboard",
                    description: Text("Sub-agents, shells, the plan, changed files, pull requests, and what agents add show here.")
                )
                .padding(.top, 40)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(sections.enumerated()), id: \.element) { index, section in
                        if index > 0 { Divider().padding(.leading, 50) }
                        NavigationLink(value: PanelPage.section(section)) {
                            PanelLine(
                                symbol: section.symbol, tint: section.tint, title: section.title,
                                live: section.live(in: transcript, workers: workers)
                            ) {
                                Text(section.summary(of: transcript, workers: workers)).monospacedDigit()
                            }
                        }
                    }
                    ForEach(Array(panels.enumerated()), id: \.element.id) { index, listed in
                        if index > 0 || !sections.isEmpty { Divider().padding(.leading, 50) }
                        NavigationLink(value: PanelPage.panel(listed.id)) {
                            PanelLine(symbol: "rectangle.3.group.fill", tint: .indigo, title: listed.panel.title, progress: listed.panel.belowHeader) {
                                if let badge = listed.panel.badge { RailBadgeView(badge: badge) }
                            }
                        }
                    }
                }
                .buttonStyle(.plain)
                .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
            }
        }
        .animation(.snappy, value: transcript.activities)
        .animation(.snappy, value: store.rail)
    }

    @ViewBuilder
    private func page(_ page: PanelPage) -> some View {
        let transcript = store.transcript?.withPullRequest(ownPage: branchPullRequest?.url)
        switch page {
        case let .section(section):
            scroll {
                if let transcript, section.shows(in: transcript, workers: workers) { sectionContent(section, transcript: transcript) }
                else { gone }
                if let problem = problems[section] {
                    Label(problem, systemImage: "exclamationmark.triangle.fill").font(.footnote).foregroundStyle(.red)
                }
            }
            .navigationTitle(section.title)
        case let .panel(id):
            let listed = store.rail.listed.first { $0.id == id }
            scroll {
                if let listed {
                    RailPanelView(
                        panel: listed.panel, owner: listed.owner, picks: picks(id), canSend: transcript?.readOnly == false,
                        draft: { store.components.offer($0); dismiss() }, send: send,
                        merge: { path.append(.pull($0)) }
                    )
                } else {
                    gone
                }
            }
            .navigationTitle(listed?.panel.title ?? "")
        case let .pull(pull):
            if let route = ChatPullRequestList.route(pull) {
                PullRequestDetailScreen(route: route, title: GitHubDirect.shared.title(for: route))
            }
        }
    }

    /// Its agent took it away while the page was open.
    private var gone: some View {
        ContentUnavailableView("No longer here", systemImage: "tray", description: Text("The agent removed it, or it ended."))
            .padding(.top, 40)
    }

    private func scroll(@ViewBuilder _ content: () -> some View) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Tokens.Space.xl, content: content)
                .frame(maxWidth: 680, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
        }
        .background(Color(.systemGroupedBackground))
        .navigationBarTitleDisplayMode(.inline)
    }

    private var workerRows: some View {
        LazyVStack(spacing: Tokens.Space.s) {
            ForEach(workers) { worker in
                Button { openWorker(worker) } label: {
                    HStack(spacing: Tokens.Space.m) {
                        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                            Text(worker.title.isEmpty ? (worker.agent ?? "Chat") : worker.title)
                                .lineLimit(2).multilineTextAlignment(.leading)
                            StatusLine(line: .of(worker))
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                    .padding(Tokens.Space.l)
                    .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }

    @ViewBuilder
    private func sectionContent(_ section: PanelSection, transcript: Transcript) -> some View {
        switch section {
        case .subagents, .shells, .monitors:
            if section == .subagents, !workers.isEmpty {
                workerRows
            }
            if let group = section.kind.map({ transcript.activityGroup($0) }), !group.isEmpty {
                ActivityList(
                    group: group,
                    canStop: !transcript.readOnly,
                    stopping: stopping,
                    stop: { stop($0, on: section) }
                )
            }
        case .plan: PlanList(plan: transcript.plan)
        case .changed:
            VStack(spacing: 8) {
                ForEach(transcript.changedFiles) { DiffBlock(path: $0.path, old: $0.old, new: $0.new) }
            }
        case .pullRequests:
            let listed = transcript.pullRequests(ownPage: branchPullRequest?.url)
            ChatPullRequestList(own: listed.own, ownTone: branchPullRequest?.tone, mentioned: listed.mentioned)
            if let own = listed.own, !transcript.readOnly {
                NavigationLink {
                    AutomationScreen(device: key.device, watchPane: key.pane,
                        watch: AutomationWatch(slug: own.repo, number: own.number))
                } label: { Label("Watch for changes · #\(own.number)", systemImage: "eye") }
            }
        }
    }

    /// Sends what a panel's button carries, which the person confirmed.
    /// Closing first shows the chat, where the prompt appears at once; one
    /// that fails goes to the message box, with the reason.
    private func send(_ text: String) {
        let outgoing = store.sending(text, uploads: [])
        dismiss()
        Task {
            let failure = await deliver(text)
            store.sent(outgoing, failed: failure != nil)
            if let failure { model.giveBack(text, to: store, because: failure) }
        }
    }

    /// Why `text` was not sent, or nil once the chat took it.
    private func deliver(_ text: String) async -> String? {
        // What the phone still holds for this chat was written first.
        if !model.fleet.demo, let machine = model.fleet.machines.first(where: { $0.id == key.device }) {
            await model.fleet.outbox.load()
            guard model.fleet.outbox.canSendContext(key, machine.computer.fingerprint) else {
                return "Messages saved on this phone go first. Send or remove them, then send this one."
            }
        }
        return await model.fleet.send(.prompt(text: text, shortcuts: model.shortcuts.hints), to: key)
    }

    private func picks(_ panel: String) -> Binding<RailPicks> {
        Binding(get: { model.fleet.railPicks[key, panel] }, set: { model.fleet.railPicks[key, panel] = $0 })
    }

    /// How long a Stop the chat accepted may take to end its activity.
    /// The chat accepting the command is not the agent stopping it: an
    /// agent that refuses says so only in a notice, so after this the
    /// button comes back and the person can try again.
    static let stopWait = Duration.seconds(10)

    private func stop(_ activity: AgentActivity, on section: PanelSection) {
        let id = activity.callId
        problems[section] = nil
        stopping.insert(id)
        Task {
            let failure = await model.fleet.send(.stopActivity(callId: id), to: key)
            if failure == nil { try? await Task.sleep(for: Self.stopWait) }
            else if path.contains(.section(section)) { problems[section] = failure }
            stopping.remove(id)
        }
    }
}

/// The panel's sections, in the order it shows them: pull requests first,
/// where a long list of changed files cannot push them out of sight, then
/// the desktop rail's order.
enum PanelSection: CaseIterable, Identifiable, Hashable {
    case pullRequests, subagents, shells, monitors, plan, changed

    var id: Self { self }

    var kind: AgentActivityKind? {
        switch self {
        case .subagents: .subagent
        case .shells: .shell
        case .monitors: .monitor
        case .plan, .changed, .pullRequests: nil
        }
    }

    var title: String {
        switch self {
        case .subagents: "Sub-agents"
        case .shells: "Shells"
        case .monitors: "Monitors"
        case .plan: "Plan"
        case .changed: "Changed"
        case .pullRequests: "Pull requests"
        }
    }

    var symbol: String {
        switch self {
        case .subagents: "person.2.fill"
        case .shells: "apple.terminal.fill"
        case .monitors: "waveform.path.ecg"
        case .plan: "checklist"
        case .changed: "doc.on.doc.fill"
        case .pullRequests: "arrow.triangle.pull"
        }
    }

    var tint: Color {
        switch self {
        case .subagents: .purple
        case .shells: .teal
        case .monitors: .pink
        case .plan: .orange
        case .changed: .blue
        case .pullRequests: .green
        }
    }

    func shows(in transcript: Transcript, workers: [Home.ChatRow]) -> Bool {
        if self == .subagents, !workers.isEmpty { return true }
        return switch self {
        case .subagents, .shells, .monitors: kind.map { !transcript.activityGroup($0).isEmpty } ?? false
        case .plan: !transcript.plan.isEmpty
        case .changed: !transcript.changedFiles.isEmpty
        case .pullRequests: !transcript.pullRequests.isEmpty
        }
    }

    /// Something in it runs now.
    func live(in transcript: Transcript, workers: [Home.ChatRow]) -> Bool {
        if self == .subagents, workers.contains(where: \.workerRunning) { return true }
        return kind.map { !transcript.activityGroup($0).running.isEmpty } ?? false
    }

    func summary(of transcript: Transcript, workers: [Home.ChatRow]) -> String {
        switch self {
        case .subagents, .shells, .monitors:
            guard let kind else { return "" }
            let group = transcript.activityGroup(kind)
            let chats = self == .subagents ? workers : []
            let running = group.running.count + chats.count(where: \.workerRunning)
            if running > 0 { return "\(running) running" }
            return chats.isEmpty ? "\(group.ended.count) ended" : "\(group.ended.count + chats.count)"
        case .plan:
            return "\(transcript.plan.count { $0.status == .completed }) of \(transcript.plan.count)"
        case .changed:
            let count = transcript.changedFiles.count
            return "\(count) file\(count == 1 ? "" : "s")"
        case .pullRequests:
            let count = transcript.pullRequests.count
            return "\(count)"
        }
    }
}

/// A page the sheet pushes.
enum PanelPage: Hashable {
    case section(PanelSection)
    /// A panel, by `ChatRail.Listed.id`.
    case panel(String)
    /// Detail opened from the pull request list or a panel's merge button.
    case pull(ChatPullRequest)
}

/// One line of the sheet: what it is, how it stands, and a way in.
struct PanelLine<Trailing: View>: View {
    let symbol: String
    let tint: Color
    let title: String
    var live = false
    var progress: RailProgress?
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: Tokens.Space.l) {
            Image(systemName: symbol).foregroundStyle(tint).symbolEffect(.pulse, isActive: live).frame(width: 26)
            VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                Text(title).font(.body).lineLimit(1)
                if let progress { RailBar(progress: progress) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing.font(.subheadline).foregroundStyle(.secondary)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, Tokens.Space.l)
        .frame(minHeight: 50)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

/// A section's activities: running ones as cards, what ended folded under
/// them.
private struct ActivityList: View {
    let group: AgentActivityGroup
    let canStop: Bool
    let stopping: Set<String>
    let stop: (AgentActivity) -> Void
    @State private var showsEnded = false

    /// Ended rows listed at most; the rest are counted.
    private static let endedRows = 24

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(group.running) { activity in
                RunningRow(
                    activity: activity,
                    canStop: canStop && activity.stoppable,
                    stopping: stopping.contains(activity.callId)
                ) { stop(activity) }
                .transition(.opacity.combined(with: .scale(scale: 0.97)))
            }
            if !group.ended.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    Button {
                        withAnimation(.snappy) { showsEnded.toggle() }
                    } label: {
                        HStack {
                            Text("\(group.ended.count) ended").font(.subheadline.weight(.medium))
                            Spacer()
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                                .rotationEffect(.degrees(showsEnded ? 90 : 0))
                        }
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 14).padding(.vertical, 11)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    if showsEnded {
                        ForEach(group.ended.prefix(Self.endedRows)) { activity in
                            Divider().padding(.leading, 14)
                            EndedRow(activity: activity)
                        }
                        if group.ended.count > Self.endedRows {
                            Divider().padding(.leading, 14)
                            Text("\(group.ended.count - Self.endedRows) more")
                                .font(.caption).foregroundStyle(.secondary).padding(14)
                        }
                    }
                }
                .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: 14))
            }
        }
    }
}

private struct RunningRow: View {
    let activity: AgentActivity
    let canStop: Bool
    let stopping: Bool
    let stop: () -> Void

    var body: some View {
        let section = PanelSection.allCases.first { $0.kind == activity.kind.section } ?? .shells
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: section.symbol)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(section.tint)
                .symbolEffect(.pulse)
                .frame(width: 34, height: 34)
                .background(section.tint.opacity(0.15), in: .rect(cornerRadius: 10))
            VStack(alignment: .leading, spacing: 4) {
                Text(activity.label)
                    .font(activity.kind.section == .shell ? .subheadline.monospaced() : .subheadline.weight(.semibold))
                    .lineLimit(3)
                if let detail = activity.detail, !detail.isEmpty {
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                }
                Text(timerInterval: Date(milliseconds: activity.startedMs)...Date.distantFuture, countsDown: false)
                    .font(.caption.monospacedDigit()).foregroundStyle(.tertiary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if canStop {
                Button(action: stop) {
                    if stopping {
                        ProgressView().controlSize(.small).frame(width: 30, height: 30)
                    } else {
                        Image(systemName: "stop.fill")
                            .font(.caption.weight(.bold))
                            .foregroundStyle(.red)
                            .frame(width: 30, height: 30)
                            .background(.red.opacity(0.14), in: .circle)
                    }
                }
                .buttonStyle(.plain)
                .disabled(stopping)
                .accessibilityLabel("Stop")
            }
        }
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: 14))
        .contextMenu {
            Button { UIPasteboard.general.string = activity.label } label: { Label("Copy", systemImage: "doc.on.doc") }
            if canStop {
                Button(role: .destructive, action: stop) { Label("Stop", systemImage: "stop.fill") }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct EndedRow: View {
    let activity: AgentActivity

    var body: some View {
        let (symbol, tint, word): (String, Color, String) = switch activity.state {
        case .failed: ("xmark.circle.fill", .red, "Failed")
        case .killed: ("stop.circle.fill", .secondary, "Stopped")
        case .running, .finished: ("checkmark.circle.fill", .green, "Done")
        }
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: symbol).foregroundStyle(tint).accessibilityLabel(word)
            Text(activity.label)
                .font(activity.kind.section == .shell ? .footnote.monospaced() : .footnote)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let finished = activity.finishedMs {
                Text(Duration.milliseconds(Int64(finished.saturatingSubtract(activity.startedMs))).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .narrow)))
                    .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
    }
}

private struct PlanList: View {
    let plan: [PlanEntry]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(plan.enumerated()), id: \.offset) { index, step in
                if index > 0 { Divider().padding(.leading, 42) }
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    icon(step.status).frame(width: 20)
                    Text(step.content)
                        .font(step.status == .inProgress ? .subheadline.weight(.semibold) : .subheadline)
                        .foregroundStyle(step.status == .completed ? .secondary : .primary)
                        .strikethrough(step.status == .completed, color: .secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 12).padding(.vertical, 10)
            }
        }
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: 14))
    }

    @ViewBuilder
    private func icon(_ status: PlanStatus) -> some View {
        switch status {
        case .completed: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        case .inProgress:
            Image(systemName: "circle.dotted.circle").foregroundStyle(.orange)
                .symbolEffect(.rotate, options: .repeat(.continuous))
        case .pending: Image(systemName: "circle").foregroundStyle(.tertiary)
        }
    }
}

/// The chat header's button for the panel, counting what runs. Always there:
/// before the agent reports anything, the panel says what it will show.
struct AgentPanelButton: View {
    let running: Int
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            // The count sits on the icon, so work starting moves nothing.
            Image(systemName: "list.bullet.clipboard")
                .symbolEffect(.pulse, isActive: running > 0)
                .modifier(BarButtonFrame())
                .overlay(alignment: .topTrailing) {
                    if running > 0 {
                        Text(running > 99 ? "99+" : "\(running)")
                            .font(.system(size: Tokens.Icon.badge, weight: .bold)).monospacedDigit()
                            .contentTransition(.numericText())
                            .foregroundStyle(.white)
                            .padding(.horizontal, 4)
                            .frame(minWidth: 16, minHeight: 16)
                            .background(.tint, in: .capsule)
                            .padding(.top, 4)
                            .padding(.trailing, 2)
                    }
                }
        }
        .accessibilityIdentifier("chat-bar-activity")
        .accessibilityLabel("Activity")
        .accessibilityValue(running > 0 ? "\(running) running" : "")
        .accessibilityHint("Shows what needs you, sub-agents, shells, the plan, changed files, pull requests, and agents’ panels")
    }
}

private extension Date {
    init(milliseconds: UInt64) { self.init(timeIntervalSince1970: Double(milliseconds) / 1000) }
}

private extension UInt64 {
    func saturatingSubtract(_ other: UInt64) -> UInt64 { self > other ? self - other : 0 }
}
