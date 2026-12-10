import SwiftUI

// The chat's Activity sheet with what the desktop's context pane gained:
// pull request checks, Greptile findings, panels agents and worktrees post,
// and automations. A: the desktop's sections, all inline. B: what needs you
// first, the rest one line each that opens a page. C: three tabs. D: the
// pull request as the sheet's card, its review and checks inside it.

// MARK: Sample

private enum Severity: String {
    case p0 = "P0", p1 = "P1", p2 = "P2"
    var color: Color { switch self { case .p0: .red; case .p1: .orange; case .p2: .blue } }
}

private struct Finding: Identifiable {
    var id: String { title }
    var severity: Severity
    var title: String
    var place: String
    var rule: String?
    var security = false
}

private let findings = [
    Finding(severity: .p0, title: "Token is written to the debug log", place: "fleet/lease.rs:214", rule: "CWE-532", security: true),
    Finding(severity: .p1, title: "Retry loop never resets its backoff", place: "relay/client.rs:88"),
    Finding(severity: .p2, title: "Unbounded channel in the poller", place: "hub/poll.rs:41"),
]

private struct Check: Identifiable {
    var id: String { name }
    var name: String
    var step: String
    var state: String
    var color: Color
    var symbol: String
}

private let checks = [
    Check(name: "Windows / test", step: "Run cargo nextest", state: "failed", color: .red, symbol: "xmark.circle.fill"),
    Check(name: "Android", step: "Gradle assembleDebug", state: "6m 0s", color: .blue, symbol: "circle.dotted.circle"),
]

// MARK: Parts

private let ground = Color(.secondarySystemGroupedBackground)

private struct Tag: View {
    var text: String
    var color: Color = .secondary
    var body: some View {
        Text(text).font(.caption.weight(.semibold).monospacedDigit()).foregroundStyle(color)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(color.opacity(0.15), in: .capsule).fixedSize()
    }
}

private struct CardBox<Content: View>: View {
    var tint: Color?
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background((tint ?? .clear).opacity(0.10))
            .background(ground)
            .clipShape(.rect(cornerRadius: 16))
            .overlay { if let tint { RoundedRectangle(cornerRadius: 16).strokeBorder(tint.opacity(0.35)) } }
    }
}

private struct Head: View {
    var symbol: String
    var tint: Color
    var title: String
    var origin: String?
    var tag: String
    var tagColor: Color = .secondary
    var open = true
    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).foregroundStyle(tint).frame(width: 22)
            Text(title).font(.headline).lineLimit(1)
            if let origin { Text(origin).font(.caption).foregroundStyle(.secondary) }
            Spacer(minLength: 4)
            Tag(text: tag, color: tagColor)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                .rotationEffect(.degrees(open ? 90 : 0))
        }
    }
}

private struct PullTitle: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline) {
                Text("Reconnect the relay without losing input").font(.subheadline.weight(.semibold)).lineLimit(2)
                Spacer(minLength: 6)
                Tag(text: "#2119", color: .red)
            }
            HStack {
                Text("relay-backoff → main").font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1)
                Spacer()
                Text("Blocked").font(.caption.weight(.semibold)).foregroundStyle(.orange)
            }
        }
    }
}

private struct CheckBar: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            GeometryReader { geo in
                HStack(spacing: 2) {
                    Capsule().fill(.green).frame(width: geo.size.width * 0.76)
                    Capsule().fill(.red).frame(width: geo.size.width * 0.10)
                    Capsule().fill(.blue.opacity(0.7))
                }
            }
            .frame(height: 5)
            Text("18 of 21 checks passed").font(.caption).foregroundStyle(.secondary)
        }
    }
}

private struct CheckRow: View {
    var check: Check
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: check.symbol).font(.footnote).foregroundStyle(check.color)
            VStack(alignment: .leading, spacing: 1) {
                Text(check.name).font(.footnote.weight(.medium))
                Text(check.step).font(.caption.monospaced()).foregroundStyle(.secondary)
            }
            Spacer()
            Text(check.state).font(.caption.monospacedDigit()).foregroundStyle(check.color)
        }
    }
}

private struct FindingRow: View {
    var finding: Finding
    var fix = false
    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Tag(text: finding.severity.rawValue, color: finding.severity.color)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    if finding.security { Image(systemName: "shield.lefthalf.filled").font(.caption).foregroundStyle(.red) }
                    Text(finding.title).font(.subheadline).lineLimit(2)
                }
                HStack {
                    Text(finding.place).font(.caption.monospaced())
                    if let rule = finding.rule { Text("· \(rule)").font(.caption) }
                }
                .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            if fix { FixButton() }
        }
        .padding(.horizontal, 12).padding(.vertical, 9)
    }
}

private struct FixButton: View {
    var body: some View {
        Text("Fix").font(.footnote.weight(.semibold)).foregroundStyle(.tint)
            .padding(.horizontal, 12).padding(.vertical, 6).background(.tint.opacity(0.15), in: .capsule)
    }
}

private struct GreptileFooter: View {
    var body: some View {
        HStack(spacing: 14) {
            Text("Confidence 3/5").foregroundStyle(.secondary)
            Spacer()
            Label("Refresh", systemImage: "arrow.clockwise").foregroundStyle(.tint)
            Label("Review", systemImage: "sparkle.magnifyingglass").foregroundStyle(.tint)
        }
        .font(.footnote.weight(.medium)).padding(.horizontal, 12).padding(.vertical, 11)
    }
}

/// An agent's own panel: progress, metrics, a checklist, and its buttons.
private struct PanelBody: View {
    var buttons = true
    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack {
                Text("Verification suite").font(.subheadline)
                Spacer()
                Text("4 / 5 gates").font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            ProgressView(value: 0.8).tint(.green)
            HStack(spacing: 8) {
                metric("Unit tests", "419", .green)
                metric("Coverage", "87%", .blue)
            }
            item("Format and lint", done: true)
            item("Attach screenshots", done: false)
            if buttons {
                HStack(spacing: 8) {
                    button("Merge PR", .green)
                    button("Fix this", .red)
                    button("Copy SHA", .secondary)
                }
            }
        }
        .padding(12)
    }

    private func metric(_ label: String, _ value: String, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.title3.weight(.semibold).monospacedDigit()).foregroundStyle(color)
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(10)
        .background(.fill.quaternary, in: .rect(cornerRadius: 10))
    }

    private func item(_ text: String, done: Bool) -> some View {
        HStack(spacing: 8) {
            Image(systemName: done ? "checkmark.square.fill" : "square").foregroundStyle(done ? .green : .secondary)
            Text(text).font(.subheadline).strikethrough(done).foregroundStyle(done ? .secondary : .primary)
        }
    }

    private func button(_ text: String, _ color: Color) -> some View {
        Text(text).font(.footnote.weight(.semibold)).foregroundStyle(color == .secondary ? Color.primary : color).lineLimit(1)
            .frame(maxWidth: .infinity, minHeight: 36).background(color.opacity(0.16), in: .rect(cornerRadius: 10))
    }
}

private struct WorktreeBody: View {
    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Circle().fill(.orange).frame(width: 8, height: 8).padding(.top, 6)
            VStack(alignment: .leading, spacing: 2) {
                Text("2 advisories in Cargo.lock").font(.subheadline)
                Text("Nightly audit · 3h ago").font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            FixButton()
        }
        .padding(12)
    }
}

private struct AutomationRow: View {
    var name: String
    var scope: String
    var state: String
    var color: Color
    var progress: Double?
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(name).font(.subheadline)
                Spacer()
                Text(state).font(.caption.weight(.medium).monospacedDigit()).foregroundStyle(color)
            }
            if let progress { ProgressView(value: progress).tint(color) }
            Text(scope).font(.caption).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
    }
}

private struct AutomationRows: View {
    var body: some View {
        AutomationRow(name: "Babysit PR", scope: "this chat's PR", state: "step 3/5", color: .blue, progress: 0.6)
        Divider().padding(.leading, 12)
        AutomationRow(name: "Nightly audit", scope: "this worktree · 02:00", state: "passed", color: .green)
    }
}

/// One line that opens a page.
private struct Line: View {
    var symbol: String
    var tint: Color
    var title: String
    var detail: String
    var detailColor: Color = .secondary
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).font(.footnote.weight(.semibold)).foregroundStyle(tint)
                .frame(width: 30, height: 30).background(tint.opacity(0.15), in: .rect(cornerRadius: 8))
            Text(title).font(.body).lineLimit(1)
            Spacer(minLength: 6)
            Text(detail).font(.subheadline.monospacedDigit()).foregroundStyle(detailColor).lineLimit(1)
            Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 12).padding(.vertical, 9)
    }
}

private struct Rule: View { var inset: CGFloat = 12; var body: some View { Divider().padding(.leading, inset) } }

private struct Sheet<Content: View>: View {
    var title = "Activity"
    var back = false
    var bottom = false
    @ViewBuilder var content: Content
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) { content }.padding(.horizontal, 16).padding(.vertical, 12)
            }
            .defaultScrollAnchor(bottom ? .bottom : .top)
            .background(Color(.systemGroupedBackground))
            .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if back { ToolbarItem(placement: .topBarLeading) { Image(systemName: "chevron.left") } }
                ToolbarItem(placement: .topBarTrailing) { Image(systemName: "xmark") }
            }
        }
    }
}

private struct Block<Content: View>: View {
    var head: Head
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 8) { head; content }
    }
}

private struct GreptileList: View {
    var fix = false
    var body: some View {
        ForEach(findings) { finding in
            FindingRow(finding: finding, fix: fix).background(finding.severity == .p0 ? Color.red.opacity(0.10) : .clear)
            Rule()
        }
        GreptileFooter()
    }
}

// MARK: A · the desktop's sections, inline

struct ContextSections: View {
    var state: Int
    var body: some View {
        Sheet(bottom: state == 1) {
            Block(head: Head(symbol: "arrow.triangle.pull", tint: .green, title: "Pull requests", tag: "1")) {
                CardBox {
                    VStack(alignment: .leading, spacing: 11) {
                        PullTitle(); CheckBar()
                        ForEach(checks) { CheckRow(check: $0) }
                    }
                    .padding(12)
                }
            }
            Block(head: Head(symbol: "checkmark.shield", tint: .red, title: "Greptile issues", tag: "3 open", tagColor: .red)) {
                CardBox { GreptileList() }
            }
            Block(head: Head(symbol: "sparkle", tint: .purple, title: "Release readiness", origin: "agent", tag: "4/5", tagColor: .blue)) {
                CardBox { PanelBody() }
            }
            Block(head: Head(symbol: "arrow.triangle.branch", tint: .teal, title: "Dependencies", origin: "worktree", tag: "2", tagColor: .orange)) {
                CardBox { WorktreeBody() }
            }
            Block(head: Head(symbol: "bolt.fill", tint: .yellow, title: "Automations", tag: "1 running", tagColor: .blue)) {
                CardBox { AutomationRows() }
            }
            Head(symbol: "checklist", tint: .orange, title: "Plan", tag: "2 of 3", open: false)
            Head(symbol: "doc.on.doc.fill", tint: .blue, title: "Changed", tag: "4 files", open: false)
        }
    }
}

// MARK: B · what needs you first

struct ContextAttention: View {
    var state: Int
    var body: some View {
        if state == 1 {
            Sheet(title: "Greptile", back: true) {
                HStack(spacing: 6) {
                    ForEach(0..<5) { Capsule().fill($0 < 3 ? Color.orange : Color(.tertiarySystemFill)).frame(height: 6) }
                    Text("3/5").font(.subheadline.weight(.semibold).monospacedDigit()).padding(.leading, 6)
                }
                CardBox { ForEach(findings) { FindingRow(finding: $0, fix: true); if $0.severity != .p2 { Rule() } } }
                VStack(spacing: 10) {
                    Text("Fix all 3 in chat").font(.headline).foregroundStyle(.white)
                        .frame(maxWidth: .infinity, minHeight: 50).background(.tint, in: .capsule)
                    Text("Ask for a new review").font(.body.weight(.medium)).foregroundStyle(.tint).frame(minHeight: 44)
                }
                .frame(maxWidth: .infinity)
            }
        } else {
            Sheet {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Needs attention").font(.headline)
                    CardBox(tint: .red) {
                        FindingRow(finding: findings[0], fix: true)
                        Rule()
                        HStack(spacing: 10) {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.red).frame(width: 30)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Windows / test failed").font(.subheadline)
                                Text("Run cargo nextest").font(.caption.monospaced()).foregroundStyle(.secondary)
                            }
                            Spacer(); FixButton()
                        }
                        .padding(.horizontal, 12).padding(.vertical, 9)
                    }
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text("Review").font(.headline)
                    CardBox {
                        Line(symbol: "arrow.triangle.pull", tint: .red, title: "#2119", detail: "18 of 21 checks", detailColor: .red); Rule(inset: 54)
                        Line(symbol: "checkmark.shield", tint: .orange, title: "Greptile", detail: "3 open · 3/5", detailColor: .orange); Rule(inset: 54)
                        Line(symbol: "doc.on.doc.fill", tint: .blue, title: "Changed", detail: "4 files")
                    }
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text("Panels").font(.headline)
                    CardBox {
                        Line(symbol: "sparkle", tint: .purple, title: "Release readiness", detail: "4/5"); Rule(inset: 54)
                        Line(symbol: "arrow.triangle.branch", tint: .teal, title: "Dependencies", detail: "2 advisories")
                    }
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text("Work").font(.headline)
                    CardBox {
                        Line(symbol: "bolt.fill", tint: .yellow, title: "Automations", detail: "1 running", detailColor: .blue); Rule(inset: 54)
                        Line(symbol: "checklist", tint: .orange, title: "Plan", detail: "2 of 3"); Rule(inset: 54)
                        Line(symbol: "apple.terminal.fill", tint: .teal, title: "Shells", detail: "1 running", detailColor: .blue)
                    }
                }
            }
        }
    }
}

// MARK: C · three tabs

struct ContextTabs: View {
    var state: Int
    var body: some View {
        Sheet {
            Picker("", selection: .constant(state)) {
                Text("Review · 4").tag(0); Text("Panels · 2").tag(1); Text("Work · 3").tag(2)
            }
            .pickerStyle(.segmented)
            if state == 0 {
                CardBox {
                    VStack(alignment: .leading, spacing: 11) {
                        PullTitle(); CheckBar(); ForEach(checks) { CheckRow(check: $0) }
                    }
                    .padding(12)
                }
                Block(head: Head(symbol: "checkmark.shield", tint: .red, title: "Greptile issues", tag: "3 open", tagColor: .red)) {
                    CardBox { GreptileList(fix: true) }
                }
                Head(symbol: "doc.on.doc.fill", tint: .blue, title: "Changed", tag: "4 files", open: false)
            } else {
                Block(head: Head(symbol: "sparkle", tint: .purple, title: "Release readiness", origin: "agent", tag: "4/5", tagColor: .blue)) {
                    CardBox { PanelBody() }
                }
                Block(head: Head(symbol: "arrow.triangle.branch", tint: .teal, title: "Dependencies", origin: "worktree", tag: "2", tagColor: .orange)) {
                    CardBox { WorktreeBody() }
                }
            }
        }
    }
}

// MARK: D · the pull request is the card

struct ContextHub: View {
    var state: Int

    private func tile(_ value: String, _ label: String, _ color: Color, on: Bool) -> some View {
        VStack(spacing: 2) {
            Text(value).font(.title3.weight(.semibold).monospacedDigit()).foregroundStyle(color)
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity).padding(.vertical, 9)
        .background(on ? color.opacity(0.18) : Color(.tertiarySystemFill), in: .rect(cornerRadius: 12))
        .overlay { if on { RoundedRectangle(cornerRadius: 12).strokeBorder(color.opacity(0.5)) } }
    }

    var body: some View {
        Sheet {
            CardBox {
                VStack(alignment: .leading, spacing: 12) {
                    PullTitle()
                    HStack(spacing: 8) {
                        tile("18/21", "Checks", .red, on: state == 1)
                        tile("3", "Greptile", .orange, on: state == 0)
                        tile("2", "Threads", .blue, on: false)
                        tile("4", "Files", .secondary, on: false)
                    }
                }
                .padding(12)
                Divider()
                if state == 0 {
                    GreptileList(fix: true)
                } else {
                    VStack(alignment: .leading, spacing: 12) {
                        CheckBar()
                        ForEach(checks) { CheckRow(check: $0) }
                        HStack { FixButton(); Text("Log").font(.footnote.weight(.semibold)).padding(.horizontal, 12).padding(.vertical, 6).background(.fill.tertiary, in: .capsule) }
                    }
                    .padding(12)
                }
            }
            Block(head: Head(symbol: "sparkle", tint: .purple, title: "Release readiness", origin: "agent", tag: "4/5", tagColor: .blue)) {
                CardBox { PanelBody(buttons: state == 1) }
            }
            CardBox {
                Line(symbol: "arrow.triangle.branch", tint: .teal, title: "Dependencies", detail: "2 advisories"); Rule(inset: 54)
                Line(symbol: "bolt.fill", tint: .yellow, title: "Automations", detail: "1 running", detailColor: .blue); Rule(inset: 54)
                Line(symbol: "checklist", tint: .orange, title: "Plan", detail: "2 of 3"); Rule(inset: 54)
                Line(symbol: "apple.terminal.fill", tint: .teal, title: "Shells", detail: "1 running", detailColor: .blue)
            }
        }
    }
}
