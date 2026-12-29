import SheprdRemoteCore
import SwiftUI

extension RailTone {
    var color: Color {
        switch self {
        case .normal: .primary
        case .muted: .secondary
        case .accent: .accentColor
        case .success: Tokens.ToneInk.ready
        case .warning: Tokens.ToneInk.waiting
        case .danger: Tokens.ToneInk.attention
        case .purple: Tokens.ToneInk.merged
        }
    }

    /// What a dot says to someone who does not see its color.
    var word: String? {
        switch self {
        case .success: "OK"
        case .warning: "Warning"
        case .danger: "Failed"
        case .normal, .muted, .accent, .purple: nil
        }
    }
}

struct RailBadgeView: View {
    let badge: RailBadge

    var body: some View {
        Text(badge.text)
            .font(.caption.weight(.semibold)).lineLimit(1)
            .foregroundStyle(badge.tone.color)
            .padding(.horizontal, Tokens.Space.m).padding(.vertical, Tokens.Space.xxs)
            .background(.fill.tertiary, in: .capsule)
    }
}

/// What needs the person, first in the sheet: a headline, then a row for
/// each thing, leading to where it is told in full.
struct RailVerdictCard: View {
    let verdict: RailVerdict
    let open: (RailVerdict.Row) -> Void
    /// Rows listed at most; the panels hold the rest.
    private static let shown = 5

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verdict.headline)
                .font(.title3.bold()).foregroundStyle(Tokens.ToneInk.attention)
                .accessibilityAddTraits(.isHeader)
                .padding(.bottom, Tokens.Space.s)
            ForEach(Array(verdict.rows.prefix(Self.shown).enumerated()), id: \.element.id) { index, row in
                if index > 0 { Divider() }
                Button { open(row) } label: {
                    HStack(spacing: Tokens.Space.l) {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(Tokens.ToneInk.attention).accessibilityLabel("Failed")
                        Text(row.title).font(.subheadline).lineLimit(2).frame(maxWidth: .infinity, alignment: .leading)
                        Text(row.detail).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                        Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                    .frame(minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
            if verdict.rows.count > Self.shown {
                Text("\(verdict.rows.count - Self.shown) more").font(.footnote).foregroundStyle(.secondary)
            }
        }
        .padding(Tokens.Space.xl)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
    }
}

/// A panel an agent or automation put in the desktop's right pane, drawn
/// with the phone's own parts. Its words are the agent's: a button that
/// sends shows the whole text first, one that merges opens the pull
/// request, and ticks and choices stay on this phone.
struct RailPanelView: View {
    let panel: RailPanel
    var owner: String?
    /// What the person set here, by the control's id.
    @Binding var picks: RailPicks
    let canSend: Bool
    let draft: (String) -> Void
    let send: (String) -> Void
    let merge: (ChatPullRequest) -> Void

    @Environment(\.openURL) private var openURL
    @State private var confirming: String?
    @State private var copied = 0

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xl) {
            if let owner { Text("From \(owner)").font(.footnote).foregroundStyle(.secondary) }
            if let progress = panel.belowHeader { progressBar(progress) }
            ForEach(Array(panel.body.enumerated()), id: \.offset) { _, part in
                component(part)
            }
            if panel.body.isEmpty, panel.belowHeader == nil {
                Text("Nothing here yet.").font(.subheadline).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .sensoryFeedback(.success, trigger: copied)
        .alert("Send to the agent?", isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }), presenting: confirming) { text in
            Button("Send") { send(text) }
            Button("Edit First") { draft(text) }
            Button("Cancel", role: .cancel) {}
        } message: { Text($0) }
    }

    @ViewBuilder
    private func component(_ part: RailComponent) -> some View {
        switch part {
        case let .text(text, tone, bold, mono):
            Text(text)
                .font(mono ? .footnote.monospaced() : .subheadline).fontWeight(bold ? .semibold : nil)
                .foregroundStyle(tone.color).textSelection(.enabled)
        case let .progress(progress): progressBar(progress)
        case let .score(label, value, max, tone, hint):
            VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                HStack(alignment: .firstTextBaseline) {
                    if let label { Text(label).font(.subheadline) }
                    Spacer()
                    Text("\(value)/\(max)").font(.title3.bold().monospacedDigit()).foregroundStyle(tone.color)
                }
                if let hint { Text(hint).font(.footnote).foregroundStyle(.secondary) }
            }
            .accessibilityElement(children: .combine)
        case let .stats(items):
            FlowRow(items: items.map(\.label)) { at in
                Text(items[at].label).font(.footnote.weight(.medium))
                    .foregroundStyle((items[at].tone ?? .normal).color)
                    .padding(.horizontal, Tokens.Space.m).padding(.vertical, Tokens.Space.xs)
                    .background(.fill.tertiary, in: .capsule)
            }
        case let .checklist(items): card { checks(items) }
        case let .list(_, items): card { rows(items) { listRow($0) } }
        case let .grid(columns, items):
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Tokens.Space.m), count: columns), spacing: Tokens.Space.m) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, metric in
                    VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                        Text(metric.label).font(.caption).foregroundStyle(.secondary)
                        Text(metric.value).font(.title3.weight(.semibold).monospacedDigit()).foregroundStyle((metric.tone ?? .normal).color)
                        if let delta = metric.delta { Text(delta).font(.caption).foregroundStyle(.secondary) }
                    }
                    // Tiles in one row are as tall as the tallest.
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .padding(Tokens.Space.l)
                    .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.sm))
                    .accessibilityElement(children: .combine)
                }
            }
        case let .keyValues(items): card { rows(items) { keyValue($0) } }
        case let .callout(title, text, tone):
            VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                if let title { Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(tone.color) }
                Text(text).font(.subheadline)
            }
            .padding(Tokens.Space.l)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(tone.color.opacity(0.10), in: .rect(cornerRadius: Tokens.Radius.sm))
        case let .group(key, title, badge, open, items):
            card {
                DisclosureGroup(isExpanded: flag("group:\(key)", open)) { checks(items) } label: {
                    HStack {
                        Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.primary)
                        Spacer()
                        if let badge { RailBadgeView(badge: badge) }
                    }
                    .frame(minHeight: 44)
                }
            }
        case let .choice(id, options, value):
            Picker("Choice", selection: Binding(get: { picks.choice(id, default: value) ?? "" }, set: { picks.choose(id, $0, default: value) })) {
                ForEach(options, id: \.self) { Text($0).tag($0) }
            }
            .pickerStyle(.segmented)
        case let .toggle(id, label, value): Toggle(label, isOn: flag(id, value)).font(.subheadline)
        case let .actions(buttons): actions(buttons.filter { !$0.conditional })
        case let .table(columns, rows): table(columns, rows)
        case let .log(lines):
            ScrollView(.horizontal) {
                VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                        Text(line.text).font(.caption.monospaced()).foregroundStyle((line.tone ?? .normal).color)
                    }
                }
                .textSelection(.enabled).padding(Tokens.Space.l)
            }
            .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.sm))
        case .divider: Divider()
        }
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .padding(.horizontal, Tokens.Space.l)
            .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
    }

    private func rows<Item, Row: View>(_ items: [Item], @ViewBuilder row: @escaping (Item) -> Row) -> some View {
        ForEach(Array(items.enumerated()), id: \.offset) { index, item in
            if index > 0 { Divider() }
            row(item).padding(.vertical, Tokens.Space.m).frame(minHeight: 44)
        }
    }

    private func progressBar(_ progress: RailProgress) -> some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
            if let label = progress.label { Text(label).font(.subheadline) }
            if progress.segments.isEmpty, progress.fraction == nil { ProgressView().controlSize(.small) }
            else { RailBar(progress: progress) }
            if !progress.segments.isEmpty {
                FlowRow(items: progress.segments.map(\.label)) { at in
                    HStack(spacing: Tokens.Space.xs) {
                        Circle().fill((progress.segments[at].tone ?? .normal).color).frame(width: 6, height: 6)
                        Text(progress.segments[at].label).font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
            if let caption = progress.caption { Text(caption).font(.footnote).foregroundStyle(.secondary) }
        }
        .accessibilityElement(children: .combine)
    }

    private func checks(_ items: [RailCheckItem]) -> some View {
        rows(items) { item in
            let on = item.interactive ? flag(item.id, item.checked) : .constant(item.checked)
            Button { on.wrappedValue.toggle() } label: {
                HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
                    Image(systemName: on.wrappedValue ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(on.wrappedValue ? Tokens.ToneInk.ready : Color.secondary)
                    VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                        Text(item.label).font(.subheadline)
                        if let detail = item.detail { Text(detail).font(.footnote).foregroundStyle(.secondary) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if let badge = item.badge { RailBadgeView(badge: badge) }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .allowsHitTesting(item.interactive)
            .accessibilityValue(on.wrappedValue ? "Done" : "Not done")
        }
    }

    @ViewBuilder
    private func listRow(_ item: RailListItem) -> some View {
        let row = HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
            Circle().fill(item.dot.color).frame(width: 8, height: 8)
                .accessibilityHidden(item.dot.word == nil).accessibilityLabel(item.dot.word ?? "")
            VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                Text(item.title).font(item.mono ? .footnote.monospaced() : .subheadline)
                if let subtitle = item.subtitle { Text(subtitle).font(.footnote).foregroundStyle(.secondary) }
                if let spark = item.spark { ProgressView(value: Double(min(spark, 100)), total: 100).tint(item.dot.color) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let value = item.value { Text(value).font(.footnote.monospacedDigit()).foregroundStyle(.secondary) }
            if let badge = item.badge { RailBadgeView(badge: badge) }
        }
        .contentShape(.rect)
        if let action = item.action, canSend || !action.writes {
            // A row's text to send is only ever drafted, as on the desktop.
            Button { if case let .send(text) = action { draft(text) } else { perform(action) } } label: { row }
                .buttonStyle(.plain)
        } else {
            row.accessibilityElement(children: .combine)
        }
    }

    private func keyValue(_ item: RailKeyValue) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Tokens.Space.l) {
            Text(item.key).font(.subheadline).foregroundStyle(.secondary)
            Spacer()
            if let badge = item.badge { RailBadgeView(badge: badge) }
            if let link = item.link { Link(item.value, destination: link).font(.subheadline) }
            else { Text(item.value).font(item.mono == true ? .footnote.monospaced() : .subheadline).multilineTextAlignment(.trailing) }
            if item.copy == true {
                Button { copy(item.value) } label: { Image(systemName: "doc.on.doc").frame(width: 44, height: 44) }
                    .accessibilityLabel("Copy \(item.key)")
            }
        }
    }

    @ViewBuilder
    private func actions(_ buttons: [RailButton]) -> some View {
        if !buttons.isEmpty {
            VStack(spacing: Tokens.Space.m) {
                ForEach(Array(buttons.enumerated()), id: \.offset) { _, button in
                    Button { perform(button.action) } label: { Text(button.label).frame(maxWidth: .infinity, minHeight: 32) }
                        .buttonStyle(.bordered)
                        .tint(button.tone == .normal || button.tone == .muted ? .accentColor : button.tone.color)
                        .disabled(!canSend && button.action.writes)
                }
            }
        }
    }

    private func table(_ columns: [String], _ rows: [[RailCell]]) -> some View {
        ScrollView(.horizontal) {
            Grid(alignment: .leading, horizontalSpacing: Tokens.Space.xl, verticalSpacing: Tokens.Space.m) {
                GridRow { ForEach(Array(columns.enumerated()), id: \.offset) { Text($1).font(.caption).foregroundStyle(.secondary) } }
                ForEach(Array(rows.enumerated()), id: \.offset) { _, cells in
                    GridRow {
                        ForEach(Array(cells.enumerated()), id: \.offset) { _, cell in
                            switch cell {
                            case let .text(text): Text(text).font(.subheadline)
                            case let .badge(badge): RailBadgeView(badge: badge)
                            }
                        }
                    }
                }
            }
            .padding(Tokens.Space.l)
        }
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: Tokens.Radius.md))
    }

    private func flag(_ id: String, _ value: Bool) -> Binding<Bool> {
        Binding(get: { picks.isOn(id, default: value) }, set: { picks.set(id, on: $0, default: value) })
    }

    private func copy(_ text: String) {
        UIPasteboard.general.string = text
        copied += 1
    }

    private func perform(_ action: RailAction) {
        switch action {
        case let .draft(text): draft(text)
        case let .send(text): confirming = text
        case let .open(url): openURL(url)
        case let .copy(text): copy(text)
        case let .merge(pull): merge(pull)
        }
    }
}

private extension RailAction {
    /// It puts words in the chat, which a read-only one does not take.
    var writes: Bool {
        switch self {
        case .draft, .send: true
        case .open, .copy, .merge: false
        }
    }
}

/// Pills that wrap onto the next line. One wider than a whole line wraps
/// its own words.
private struct FlowRow<Pill: View>: View {
    let items: [String]
    @ViewBuilder let pill: (Int) -> Pill

    var body: some View {
        WrapLayout(spacing: Tokens.Space.s) { ForEach(items.indices, id: \.self) { pill($0) } }
    }
}

private struct WrapLayout: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        place(subviews, width: proposal.width ?? .infinity).size
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        for (view, point) in zip(subviews, place(subviews, width: bounds.width).points) {
            view.place(
                at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y),
                proposal: ProposedViewSize(width: bounds.width, height: nil)
            )
        }
    }

    private func place(_ subviews: Subviews, width: CGFloat) -> (points: [CGPoint], size: CGSize) {
        var (points, x, y, line, widest) = ([CGPoint](), CGFloat.zero, CGFloat.zero, CGFloat.zero, CGFloat.zero)
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0, x + size.width > width { (x, y, line) = (0, y + line + spacing, 0) }
            points.append(CGPoint(x: x, y: y))
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return (points, CGSize(width: widest, height: y + line))
    }
}

/// A panel's progress as a bar alone: its segments side by side when it has
/// them, else how much is done. Nothing when it cannot say.
struct RailBar: View {
    let progress: RailProgress

    var body: some View {
        if !progress.segments.isEmpty {
            GeometryReader { space in
                HStack(spacing: 0) {
                    ForEach(Array(progress.shares.enumerated()), id: \.offset) { at, share in
                        Rectangle().fill((progress.segments[at].tone ?? .normal).color).frame(width: space.size.width * share)
                    }
                }
            }
            .frame(height: 4)
            .background(.fill.tertiary)
            .clipShape(.capsule)
            .accessibilityElement()
            .accessibilityLabel(progress.segments.map { "\($0.label) \($0.value)" }.joined(separator: ", "))
        } else if let fraction = progress.fraction {
            ProgressView(value: fraction).tint(progress.tone.color)
        }
    }
}
