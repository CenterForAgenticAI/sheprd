import SheprdRemoteCore
import SwiftUI

/// An agent's mark: its logo, the one Sheprd and the web app draw
/// (`assets/icons/agent-*.svg`), on its brand's color, or on a plain tile
/// for marks without one.
struct AgentIcon: View {
    var agent: String?
    var size: CGFloat = 28

    private var look: (mark: String, tile: AnyShapeStyle, ink: Color) {
        let mark = AgentMark.named(agent)
        let brand: [String: Color] = [
            "claude": Color(red: 0xD9 / 255, green: 0x64 / 255, blue: 0x3A / 255),
            "codex": Color(red: 0x11 / 255, green: 0x11 / 255, blue: 0x11 / 255),
            "gemini": Color(red: 0x3B / 255, green: 0x7C / 255, blue: 0xF0 / 255),
            "copilot": Color(red: 0x6E / 255, green: 0x40 / 255, blue: 0xC9 / 255),
        ]
        guard let tile = brand[mark] else { return (mark, AnyShapeStyle(.fill.secondary), .primary) }
        return (mark, AnyShapeStyle(tile), .white)
    }

    var body: some View {
        let look = look
        Image("Agents/\(look.mark)")
            .resizable()
            .renderingMode(.template)
            .scaledToFit()
            .foregroundStyle(look.ink)
            .frame(width: size * 0.62, height: size * 0.62)
            .frame(width: size, height: size)
            .background(look.tile, in: .rect(cornerRadius: size * 0.28))
            .accessibilityLabel(agent ?? "Agent")
    }
}

/// Sheprd's working orbit: a faint ring with an arc turning on it once
/// every `period`. Every orbit reads the same clock, so all working
/// agents turn in step, as on the desktop. Held still under Reduce Motion.
struct WorkingOrbit: View {
    var color: Color = Home.AgentStatus.working.color
    var lineWidth: CGFloat = 1.8
    @Environment(\.accessibilityReduceMotion) private var still

    /// One turn, as the desktop's spinner takes.
    static let period = 0.9

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30, paused: still)) { context in
            let turn = still ? 0 : context.date.timeIntervalSinceReferenceDate
                .truncatingRemainder(dividingBy: Self.period) / Self.period
            ZStack {
                Circle().stroke(color.opacity(0.3), lineWidth: lineWidth)
                // A quarter of the way round, as `status-orbit.svg` draws it.
                Circle().trim(from: 0, to: 0.25)
                    .stroke(color, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                    .rotationEffect(.degrees(-90 + 360 * turn))
            }
        }
        .accessibilityLabel("Working")
    }
}

extension Home.AgentStatus {
    /// The color Sheprd's sidebar gives this status in its default
    /// palette: red for blocked, yellow for working, teal for done, green
    /// for idle.
    var color: Color {
        switch self {
        case .blocked: .red
        case .working: .yellow
        case .done: .teal
        case .idle: .green
        case .unknown: .secondary
        }
    }
    /// The shape used alongside or in place of color when Differentiate
    /// Without Color is enabled: none while idle or unknown.
    var railSymbol: String? {
        switch self {
        case .blocked: "exclamationmark.circle.fill"
        case .working: "ellipsis.circle.fill"
        case .done: "checkmark.circle.fill"
        case .idle, .unknown: nil
        }
    }
}

/// A slim leading status rail on an agent row: red when it needs you,
/// yellow while working, teal when done, and hidden while idle or unknown.
/// When Differentiate Without Color is enabled, draws a distinct SF Symbol
/// instead of a bare colored capsule so status does not rely on color alone.
struct StatusRail: View {
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor
    var status: Home.AgentStatus
    var asking = false

    private var shown: Home.AgentStatus { asking ? .blocked : status }

    var body: some View {
        if let symbol = shown.railSymbol {
            if differentiateWithoutColor {
                Image(systemName: symbol)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(shown.color)
                    .frame(width: 12, height: 12)
                    .accessibilityLabel(shown.label)
            } else {
                Capsule()
                    .fill(shown.color)
                    .frame(width: 3.5)
                    .accessibilityLabel(shown.label)
            }
        }
    }
}

/// Places a row's leading `StatusRail` in the leading margin, stepping out
/// slightly further for the 12pt glyph when Differentiate Without Color is on.
private struct LeadingStatusRailModifier: ViewModifier {
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor
    var status: Home.AgentStatus
    var asking = false

    func body(content: Content) -> some View {
        content.overlay(alignment: differentiateWithoutColor ? .topLeading : .leading) {
            StatusRail(status: status, asking: asking)
                .padding(.vertical, differentiateWithoutColor ? 4 : 2)
                .offset(x: differentiateWithoutColor ? -15 : -11)
        }
    }
}

private extension View {
    func leadingStatusRail(status: Home.AgentStatus, asking: Bool = false) -> some View {
        modifier(LeadingStatusRailModifier(status: status, asking: asking))
    }
}

/// Compact unread dot paired with a row's trailing timestamp.
private struct InlineUnreadDot: View {
    var body: some View {
        Circle()
            .fill(.tint)
            .frame(width: 7, height: 7)
            .alignmentGuide(.firstTextBaseline) { d in d[VerticalAlignment.center] + 3.5 }
            .accessibilityLabel("Unread")
    }
}

/// Quiet metadata footer below an agent row's preview: worktree and host
/// (omitted when grouped by workspace), optional tags, and pull request badge.
private struct AgentRowFooter: View {
    @Environment(\.appFont) private var appFont
    var computerName: String
    var workspace: Home.Workspace
    var tags: [String]
    var showsComputer: Bool
    var showsWorkspace: Bool
    var showsPullRequest: Bool

    private var place: Text? {
        RowPlace.place(
            workspace: showsWorkspace ? workspace : nil,
            computer: showsComputer ? computerName : nil
        )
    }

    private var showsBadge: Bool {
        showsPullRequest && WorkspacePullRequestBadge.shows(for: workspace)
    }

    var body: some View {
        if place != nil || showsBadge {
            HStack(alignment: .center, spacing: 6) {
                if let place {
                    place
                        .font(appFont.font(for: .caption))
                        .lineLimit(1)
                        .accessibilityValue(showsWorkspace && !showsPullRequest && workspace.merged ? "Pull request merged" : "")
                }
                Spacer(minLength: 4)
                if showsBadge {
                    WorkspacePullRequestBadge(workspace: workspace).fixedSize()
                }
            }
            .padding(.top, 1)
        }
        AgentLabels(tags: tags)
    }
}

private struct AgentLabels: View {
    let tags: [String]

    var body: some View {
        if !tags.isEmpty {
            PillFlow(spacing: 4) {
                ForEach(tags, id: \.self) { TagPill(tag: $0) }
            }
            .padding(.top, 2)
        }
    }
}

struct ChatRowLabel: View {
    @Environment(\.appFont) private var appFont
    @AppStorage(RowLines.key) private var lines = RowLines.detailDefault
    @AppStorage(RowLines.titleKey) private var titleLines = RowLines.titleDefault
    var item: ChatItem
    var showsComputer = true
    /// Off on the workspace's own screen, which names it already.
    var showsWorkspace = true
    /// Off on the workspace's own screen, which lists its pull request.
    /// When on, its pill says the state to VoiceOver, so the footer does
    /// not repeat that it merged.
    var showsPullRequest = true

    var body: some View {
        // Pure typographic hierarchy: title + time, full-width preview,
        // and a quiet worktree · host footer with the pull request pill.
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                RowMarkdownText.text(title).lineLimit(RowLines.clamped(titleLines))
                    .font(appFont.font(for: .body, weight: item.unread ? .semibold : .regular))
                    .frame(maxWidth: .infinity, alignment: .leading)
                if item.drafted {
                    Image(systemName: "pencil.circle.fill")
                        .font(.footnote).foregroundStyle(.tint)
                        .accessibilityLabel("Draft not sent")
                }
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    if item.unread { InlineUnreadDot() }
                    if item.working, let started = item.chat.summary?.turnStartedMs {
                        Text(timerInterval: Date(timeIntervalSince1970: Double(started) / 1000)...Date.distantFuture, countsDown: false)
                            .font(.footnote.monospacedDigit().weight(.medium))
                            .foregroundStyle(Home.AgentStatus.working.color)
                            .fixedSize()
                    } else if !item.needsYou, let date = item.lastAnswer {
                        LastAnswer(date: date, unread: item.unread)
                    }
                }
            }
            detail
                .font(appFont.font(for: .subheadline))
                .foregroundStyle(item.unread ? .primary : .secondary)
                .lineLimit(RowLines.clamped(lines))
                .frame(maxWidth: .infinity, alignment: .leading)
            AgentRowFooter(
                computerName: item.computer.name,
                workspace: item.workspace,
                tags: item.workspace.rowLabels(agent: item.chat.labels),
                showsComputer: showsComputer,
                showsWorkspace: showsWorkspace,
                showsPullRequest: showsPullRequest
            )
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        // In the row's leading margin, so active and idle rows share one text edge.
        .leadingStatusRail(status: item.chat.status, asking: item.question != nil)
    }

    private var title: String { RowText.title(of: item) }

    private var awaitsFirstPrompt: Bool { RowText.awaitsFirstPrompt(item) }

    /// The preview line under the title (`RowText.detail`).
    private var detail: Text {
        let (symbol, said) = RowText.detail(of: item)
        let text = RowMarkdownText.text(said ?? RowText.emptyLine(item))
        guard let symbol else { return text }
        return Text("\(Image(systemName: symbol)) \(text)")
    }
}

/// What a chat's row says, worked out once for the SwiftUI rows and
/// Home's UIKit list (`HomeRowContent`) alike.
enum RowText {
    /// The chat's title, else its first prompt, else its agent's name, so a
    /// chat not yet titled still has a row that says what it is.
    static func title(of item: ChatItem) -> String {
        let title = item.chat.title.trimmingCharacters(in: .whitespacesAndNewlines)
        if !title.isEmpty { return title }
        let prompt = item.chat.summary?.firstPrompt?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !prompt.isEmpty { return String(InlineMarkdown.plainSized(prompt).characters) }
        let agent = item.chat.agent?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if awaitsFirstPrompt(item) {
            return agent.isEmpty ? String(localized: "New chat") : String(localized: "New \(agent.capitalized) chat")
        }
        return agent.isEmpty ? String(localized: "Chat") : agent.capitalized
    }

    /// A linked chat nobody has written to yet: no title, no prompt, no
    /// turn, nothing said, and nothing asked. An older computer sends no
    /// first prompt, but a chat with a turn behind it fails this anyway.
    static func awaitsFirstPrompt(_ item: ChatItem) -> Bool {
        guard let summary = item.chat.summary, item.question == nil, !item.working else { return false }
        let blank = { (text: String?) in text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true }
        return blank(item.chat.title) && blank(summary.firstPrompt) && blank(summary.lastText)
            && summary.turnStartedMs == nil && summary.lastTurnEndedMs == nil
    }

    /// The preview line under the title: a waiting question first, then the
    /// summary the person asked for while it still holds, then the latest
    /// reply; with the symbol that starts it.
    static func detail(of item: ChatItem) -> (symbol: String?, said: String?) {
        let summary = item.question == nil ? item.chat.summary?.currentRowSummary : nil
        switch summary {
        case let .ready(text, _)?:
            return ("sparkles", text)
        case .pending?:
            return ("sparkles", String(localized: "Summarizing…"))
        case let .failed(reason, _)?:
            return ("exclamationmark.triangle", String(localized: "No summary: \(reason)"))
        case .other?, nil:
            if awaitsFirstPrompt(item) { return (nil, String(localized: "Waiting for your first prompt")) }
            let said = (item.question?.title ?? item.chat.summary?.lastText.map(AgentMessage.rowLine))
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .flatMap { $0.isEmpty ? nil : $0 }
            return (nil, said)
        }
    }

    /// Never a blank line: a chat with nothing said yet says so.
    static func emptyLine(_ item: ChatItem) -> String {
        item.working ? String(localized: "Working…") : String(localized: "No messages yet")
    }

    /// What a terminal agent's screen last showed.
    static func preview(of item: TerminalItem) -> String? {
        (item.terminal.agent?.preview?.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// A terminal agent's preview line: when grouped under its workspace
    /// (`showsWorkspace == false`), keeps a meaningful custom tab label ahead
    /// of the screen preview so renamed tabs stay distinguishable.
    static func terminalPreview(of item: TerminalItem, showsWorkspace: Bool) -> String {
        let preview = preview(of: item)
        var parts: [String] = []
        if !showsWorkspace {
            let label = item.terminal.label.trimmingCharacters(in: .whitespacesAndNewlines)
            if !label.isEmpty, !label.allSatisfy(\.isNumber), label != item.title {
                parts.append(label)
            }
        }
        if let preview { parts.append(preview) }
        if !parts.isEmpty { return parts.joined(separator: " · ") }
        return item.working ? String(localized: "Working…") : String(localized: "Terminal")
    }
}

/// Where a row's agent runs, in the footer below its preview.
enum RowPlace {
    /// A workspace's name, in the color its pull request's badge has once
    /// merged, so a row whose badge is hidden still says it is done.
    static func name(of workspace: Home.Workspace) -> AttributedString {
        var name = AttributedString(workspace.label)
        if workspace.merged { name.foregroundColor = Home.PullRequest.Tone.merged.color }
        return name
    }

    static func line(_ parts: [AttributedString?]) -> AttributedString {
        parts.compactMap { $0 }.reduce(into: AttributedString()) { line, part in
            if !line.characters.isEmpty { line.append(AttributedString(" · ")) }
            line.append(part)
        }
    }

    static func computer(_ name: String) -> Text {
        Text(name)
            .italic()
            .foregroundStyle(Color.secondary.opacity(0.85))
    }

    static func workspace(_ workspace: Home.Workspace) -> Text {
        let base = Text(workspace.label).fontWeight(.medium)
        if workspace.merged {
            return base.foregroundStyle(Home.PullRequest.Tone.merged.color)
        }
        return base.foregroundStyle(Color.primary.opacity(0.78))
    }

    static func place(workspace: Home.Workspace?, computer: String?) -> Text? {
        switch (workspace, computer) {
        case let (ws?, host?):
            let sep = Text(" · ").foregroundStyle(.tertiary)
            return Text("\(Self.workspace(ws))\(sep)\(Self.computer(host))")
        case let (ws?, nil):
            return Self.workspace(ws)
        case let (nil, host?):
            return Self.computer(host)
        case (nil, nil):
            return nil
        }
    }
}

/// A terminal tab with an agent in it, such as `claude` run in a shell,
/// drawn like a chat row; it opens the terminal. A terminal glyph starts its
/// preview line, so it reads apart from a chat.
struct AgentTerminalRowLabel: View {
    @Environment(\.appFont) private var appFont
    @AppStorage(RowLines.key) private var lines = RowLines.detailDefault
    @AppStorage(RowLines.titleKey) private var titleLines = RowLines.titleDefault
    var item: TerminalItem
    var showsComputer = true
    /// Off on the workspace's own screen, which names it already.
    var showsWorkspace = true
    /// Off on the workspace's own screen, which lists its pull request.
    /// When on, its pill says the state to VoiceOver, so the footer does
    /// not repeat that it merged.
    var showsPullRequest = true

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(item.title).lineLimit(RowLines.clamped(titleLines))
                    .font(appFont.font(for: .body, weight: item.unread ? .semibold : .regular))
                    .frame(maxWidth: .infinity, alignment: .leading)
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    if item.unread { InlineUnreadDot() }
                    if !item.needsYou, !item.working, let date = item.changed {
                        LastAnswer(date: date, unread: item.unread)
                    }
                }
            }
            Text("\(Image(systemName: "apple.terminal")) \(preview)")
                .font(appFont.font(for: .subheadline))
                .foregroundStyle(item.unread ? .primary : .secondary)
                .lineLimit(RowLines.clamped(lines))
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityLabel(Text("Terminal: \(preview)"))
            AgentRowFooter(
                computerName: item.computer.name,
                workspace: item.workspace,
                tags: item.workspace.rowLabels(agent: item.agent?.labels),
                showsComputer: showsComputer,
                showsWorkspace: showsWorkspace,
                showsPullRequest: showsPullRequest
            )
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .leadingStatusRail(status: item.agent?.status ?? .unknown)
    }

    private var preview: String { RowText.terminalPreview(of: item, showsWorkspace: showsWorkspace) }
}

/// How long ago a chat last answered, as a list shows it: "now", "5m",
/// "3h", a weekday within the week, then the date.
struct LastAnswer: View {
    let date: Date
    /// The reply is unread, so the time is in the tint, as Mail shows it.
    var unread = false

    var body: some View {
        TimelineView(.everyMinute) { context in
            Text(Self.label(date, now: context.date))
                .font(.footnote.monospacedDigit().weight(unread ? .semibold : .regular))
                .foregroundStyle(unread ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                .fixedSize()
                .accessibilityLabel("Last answered \(date.formatted(.relative(presentation: .named)))")
        }
    }

    static func label(_ date: Date, now: Date) -> String {
        let seconds = now.timeIntervalSince(date)
        if seconds < 60 { return "now" }
        if seconds < 3600 { return "\(Int(seconds / 60))m" }
        if seconds < 86400 { return "\(Int(seconds / 3600))h" }
        if seconds < 6 * 86400 { return date.formatted(.dateTime.weekday(.abbreviated)) }
        return date.formatted(.dateTime.month(.abbreviated).day())
    }
}

/// A question with its options as buttons, answered in place. Its title and
/// question open the chat, to read what the question refers to.
struct AnswerCard: View {
    @Environment(AppModel.self) private var model
    @Environment(\.appFont) private var appFont
    var item: ChatItem
    var question: Permission
    /// Opens the chat, for a card outside a navigation stack, such as in
    /// Home's UIKit list; `nil` links to it instead.
    var open: (() -> Void)?
    @State private var sending = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            opener {
                VStack(alignment: .leading, spacing: 8) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text(item.chat.title)
                                .font(appFont.font(for: .subheadline, weight: .semibold))
                                .lineLimit(1)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Text("Needs you")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(Home.AgentStatus.blocked.color)
                                .fixedSize()
                        }
                        if let place = RowPlace.place(workspace: item.workspace, computer: item.computer.name) {
                            place
                                .font(appFont.font(for: .caption))
                                .lineLimit(1)
                        }
                    }
                    AgentLabels(tags: item.workspace.rowLabels(agent: item.chat.labels))
                    Text(question.title)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .accessibilityHint("Opens the chat")
            // Permissions fit on one row; a question's answers get a row each.
            let compact = question.options.allSatisfy { $0.kind != .other } && question.options.count <= 4
            if compact {
                HStack {
                    ForEach(question.options) { option in
                        if option.kind == .allowOnce {
                            Button(option.name) { answer(option) }.buttonStyle(.glassProminent).tint(Home.AgentStatus.blocked.color).lineLimit(1)
                        } else {
                            Button(option.name) { answer(option) }.buttonStyle(.glass).lineLimit(1)
                        }
                    }
                }
            } else {
                ForEach(question.options) { option in
                    Button { answer(option) } label: { Text(option.name).frame(maxWidth: .infinity) }
                        .buttonStyle(.glass)
                }
            }
            if let problem { Text(problem).font(.footnote).foregroundStyle(.red) }
        }
        .disabled(sending)
        .padding(.vertical, 14)
        .padding(.trailing, 14)
        .padding(.leading, 18)
        .background(.background.secondary, in: .rect(cornerRadius: 22))
        .overlay(alignment: .leading) {
            Capsule()
                .fill(Home.AgentStatus.blocked.color)
                .frame(width: 3.5)
                .padding(.vertical, 14)
                .padding(.leading, 6)
                .accessibilityHidden(true)
        }
        .overlay(RoundedRectangle(cornerRadius: 22).strokeBorder(Home.AgentStatus.blocked.color.opacity(0.35)))
    }

    @ViewBuilder
    private func opener(@ViewBuilder _ label: () -> some View) -> some View {
        if let open {
            Button(action: open, label: label).buttonStyle(.plain)
        } else {
            NavigationLink(value: Route.chat(item.key, title: item.chat.title), label: label)
                .buttonStyle(.plain)
                .navigationLinkIndicatorVisibility(.hidden)
        }
    }

    private func answer(_ option: PermissionOption) {
        sending = true
        Task {
            problem = await model.answer(option, to: question, in: item.key)
            sending = false
        }
    }
}

extension AppModel {
    /// Answers `question` in `key`'s chat with `option`, once the owner
    /// confirms an answer that lasts; what went wrong, if anything.
    func answer(_ option: PermissionOption, to question: Permission, in key: PaneKey) async -> String? {
        guard await OwnerCheck.allows(option) else { return nil }
        Feedback.shared.touch(.send)
        return await fleet.send(.answer(permission: question.id, option: option.id), to: key)
    }
}

extension Home.AgentStatus {
    var label: String {
        switch self {
        case .unknown: "Unknown"
        case .idle: "Idle"
        case .working: "Working"
        case .blocked: "Needs you"
        case .done: "Done"
        }
    }
}
