import SwiftUI

// Approving a commit's signature (docs/remote-signing-plan.md). State 0: a
// commit the phone checked in full. State 1: its files could not be checked
// and its author is not the person, with little time left.
// A: a short sheet over the chat, like the permission sheet.
// B: what the phone checked and what the computer says, in two cards.
// C: the changed files first, with the first one's changes open.
// D: the commit as a page with a line to sign on.

private let attention = Color(red: 0.92, green: 0.34, blue: 0.32)
private let held = Color.orange
private let ready = Color.green

private struct ChangedFile: Identifiable {
    var mark: String
    var name: String
    var folder: String
    var added: Int
    var removed: Int
    var id: String { folder + name }
    var tint: Color { mark == "A" ? ready : mark == "D" ? attention : held }
}

private enum SampleCommit {
    static let subject = "fix(relay): retry a dropped pairing dial once"
    static let body = "A relay that restarts mid-pairing closed the dial and the phone gave up. Dial again once, with the same claim."
    static let files = [
        ChangedFile(mark: "M", name: "serve.rs", folder: "src/relay", added: 24, removed: 6),
        ChangedFile(mark: "M", name: "pairing.rs", folder: "src/auth", added: 11, removed: 2),
        ChangedFile(mark: "A", name: "redial.rs", folder: "src/relay", added: 58, removed: 0),
        ChangedFile(mark: "M", name: "tests.rs", folder: "src/relay", added: 41, removed: 3),
        ChangedFile(mark: "D", name: "once.rs", folder: "src/relay", added: 0, removed: 19),
    ]
    static func author(_ state: Int) -> String { state == 1 ? "build-bot" : "Ada Martin" }
    static func email(_ state: Int) -> String { state == 1 ? "bot@example.com" : "ada@example.com" }
    static func left(_ state: Int) -> String { state == 1 ? "1:12" : "8:42" }
}

private struct FileMark: View {
    var file: ChangedFile

    var body: some View {
        Text(file.mark)
            .font(.caption.weight(.bold).monospaced())
            .frame(width: 24, height: 24)
            .background(file.tint.opacity(0.22), in: .rect(cornerRadius: 7))
    }
}

private struct FileRow: View {
    var file: ChangedFile
    var counts = false

    var body: some View {
        HStack(spacing: 12) {
            FileMark(file: file)
            VStack(alignment: .leading, spacing: 1) {
                Text(file.name).font(.body)
                Text(file.folder).font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            if counts {
                Text("+\(file.added)  −\(file.removed)").font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
            }
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
        }
    }
}

/// When nobody answers, the commit goes through without a signature.
private struct TimeLeft: View {
    var state: Int

    var body: some View {
        Label("Goes unsigned in \(SampleCommit.left(state))", systemImage: "timer")
            .font(.footnote.weight(.medium).monospacedDigit())
            .foregroundStyle(.secondary)
    }
}

private struct Warning: View {
    var symbol: String
    var title: String
    var detail: String

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol).font(.title3).foregroundStyle(held).frame(width: 26)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.weight(.semibold))
                Text(detail).font(.footnote).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(14)
        .background(held.opacity(0.14), in: .rect(cornerRadius: 16))
    }
}

private struct Warnings: View {
    var body: some View {
        VStack(spacing: 8) {
            Warning(symbol: "person.fill.questionmark", title: "The author is not you",
                    detail: "build-bot, bot@example.com")
            Warning(symbol: "doc.questionmark", title: "Files not checked",
                    detail: "studio did not send the changes, so this iPhone cannot list them.")
        }
    }
}

private struct SignBar: View {
    var state: Int

    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 12) {
                Button {} label: { Text("Deny").frame(maxWidth: .infinity) }
                    .buttonStyle(.glass).controlSize(.large)
                Button {} label: {
                    Label(state == 1 ? "Sign anyway" : "Sign", systemImage: "faceid").frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent).controlSize(.large)
            }
            TimeLeft(state: state)
        }
        .padding(.horizontal, 24).padding(.top, 10).padding(.bottom, 8)
    }
}

private struct OverChat<Sheet: View>: View {
    @ViewBuilder var sheet: Sheet

    var body: some View {
        ChatDocument().sheet(isPresented: .constant(true)) { sheet }
    }
}

private struct Card<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
            .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 20))
    }
}

// MARK: A

struct SigningPeek: View {
    var state: Int

    var body: some View {
        OverChat {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 12) {
                    Image(systemName: "signature").font(.title3).foregroundStyle(.tint)
                        .frame(width: 40, height: 40)
                        .background(.tint.opacity(0.15), in: .rect(cornerRadius: 12))
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Sign this commit?").font(.headline)
                        Text("studio says: herdr-gpui, fix/relay-retry")
                            .font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Text(SampleCommit.subject).font(.title3.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                if state == 1 {
                    Warnings()
                } else {
                    HStack(spacing: 12) {
                        Image(systemName: "checkmark.seal.fill").font(.title3).foregroundStyle(ready)
                        VStack(alignment: .leading, spacing: 1) {
                            Text("5 files changed").font(.body.weight(.medium))
                            Text("serve.rs, pairing.rs, redial.rs, +2").font(.footnote).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                    .padding(14)
                    .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 16))
                }
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 24).padding(.top, 28)
            .safeAreaInset(edge: .bottom) { SignBar(state: state) }
            .presentationDetents([.height(state == 1 ? 430 : 325)])
            .presentationDragIndicator(.visible)
        }
    }
}

// MARK: B

struct SigningTwoCards: View {
    var state: Int

    private func row(_ name: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).foregroundStyle(.secondary)
            Spacer(minLength: 16)
            Text(value).multilineTextAlignment(.trailing)
        }
        .font(.subheadline)
    }

    var body: some View {
        OverChat {
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        VStack(alignment: .leading, spacing: 8) {
                            Label("Checked by this iPhone", systemImage: "checkmark.seal.fill")
                                .font(.subheadline.weight(.semibold)).foregroundStyle(ready)
                            Card {
                                VStack(alignment: .leading, spacing: 12) {
                                    Text(SampleCommit.subject).font(.headline)
                                    Text(SampleCommit.body).font(.subheadline).foregroundStyle(.secondary)
                                    Divider()
                                    row("Author", SampleCommit.author(state))
                                    if state == 0 {
                                        Divider()
                                        ForEach(SampleCommit.files.prefix(3)) { FileRow(file: $0) }
                                        Text("Show 2 more files").font(.subheadline).foregroundStyle(.tint)
                                    }
                                }
                            }
                        }
                        if state == 1 { Warnings() }
                        VStack(alignment: .leading, spacing: 8) {
                            Label("studio says, not checked", systemImage: "quote.opening")
                                .font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
                            VStack(spacing: 10) {
                                row("Repository", "sheprd-labs/herdr-gpui")
                                row("Branch", "fix/relay-retry")
                                row("Chat", "Claude, Relay pairing")
                            }
                            .padding(16)
                            .overlay(RoundedRectangle(cornerRadius: 20)
                                .strokeBorder(.secondary.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [5, 4])))
                        }
                    }
                    .padding(.horizontal, 20).padding(.vertical, 12)
                }
                .safeAreaInset(edge: .bottom) { SignBar(state: state) }
                .navigationTitle("Sign this commit?")
                .navigationBarTitleDisplayMode(.inline)
            }
            .presentationDetents([.large])
            .presentationDragIndicator(.visible)
        }
    }
}

// MARK: C

struct SigningReview: View {
    var state: Int

    private struct DiffLine: Identifiable {
        var id: Int
        var sign: String
        var text: String
    }

    private let diff: [DiffLine] = [
        (" ", "let claim = offer.claim();"),
        ("-", "dial(relay, &claim).await?;"),
        ("+", "if dial(relay, &claim).await.is_err() {"),
        ("+", "    redial::once(relay, &claim).await?;"),
        ("+", "}"),
        (" ", "self.paired(claim)"),
    ].enumerated().map { DiffLine(id: $0.offset, sign: $0.element.0, text: $0.element.1) }

    private var openFile: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                FileMark(file: SampleCommit.files[0])
                Text("src/relay/serve.rs").font(.subheadline.weight(.medium))
                Spacer()
                Text("+24  −6").font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                Image(systemName: "chevron.down").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
            }
            .padding(14)
            ForEach(diff) { line in
                HStack(spacing: 8) {
                    Text(line.sign).foregroundStyle(.secondary)
                    Text(line.text).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .font(.system(size: 12.5, design: .monospaced))
                .padding(.horizontal, 14).padding(.vertical, 4)
                .background { Rectangle().fill(line.sign == "+" ? ready.opacity(0.16) : line.sign == "-" ? attention.opacity(0.16) : .clear) }
            }
            Color.clear.frame(height: 10)
        }
        .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 20))
        .clipShape(.rect(cornerRadius: 20))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text(SampleCommit.subject).font(.title2.weight(.bold))
                        .fixedSize(horizontal: false, vertical: true)
                    Text("\(SampleCommit.author(state)) · studio says herdr-gpui, fix/relay-retry")
                        .font(.footnote).foregroundStyle(.secondary)
                    if state == 1 {
                        Warnings()
                        Button("Ask studio again", systemImage: "arrow.clockwise") {}.font(.subheadline).padding(.top, 4)
                    } else {
                        Label("5 files, +134 −30, checked by this iPhone", systemImage: "checkmark.seal.fill")
                            .font(.footnote.weight(.medium)).foregroundStyle(ready)
                        openFile
                        VStack(spacing: 14) {
                            ForEach(SampleCommit.files.dropFirst()) { FileRow(file: $0, counts: true) }
                        }
                        .padding(14)
                        .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 20))
                    }
                }
                .padding(.horizontal, 20).padding(.top, 4)
            }
            .safeAreaInset(edge: .bottom) { SignBar(state: state) }
            .navigationTitle("Review and sign")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Later", systemImage: "xmark") {} }
            }
        }
    }
}

// MARK: D

struct SigningPage: View {
    var state: Int

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button("Deny") {}.buttonStyle(.glass)
                Spacer()
                TimeLeft(state: state)
            }
            .padding(.horizontal, 20).padding(.top, 8).padding(.bottom, 16)
            VStack(alignment: .leading, spacing: 16) {
                Text(SampleCommit.subject).font(.system(.title, design: .serif, weight: .bold))
                    .fixedSize(horizontal: false, vertical: true)
                Text(SampleCommit.body).font(.system(.body, design: .serif)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if state == 1 {
                    Warnings()
                } else {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(SampleCommit.files) { file in
                            HStack(spacing: 10) {
                                Text(file.mark).font(.footnote.weight(.bold).monospaced()).frame(width: 16)
                                Text("\(file.folder)/\(file.name)").font(.footnote.monospaced())
                            }
                        }
                        Label("Checked by this iPhone", systemImage: "checkmark.seal.fill")
                            .font(.footnote.weight(.medium)).foregroundStyle(ready).padding(.top, 2)
                    }
                }
                Spacer(minLength: 0)
                VStack(alignment: .leading, spacing: 8) {
                    HStack(alignment: .bottom, spacing: 10) {
                        Text("✕").font(.title3).foregroundStyle(.secondary)
                        Text(state == 1 ? "Hold to sign anyway" : "Hold to sign").font(.title3.weight(.medium)).foregroundStyle(.tint)
                        Spacer()
                        Image(systemName: "faceid").font(.title).foregroundStyle(.tint)
                    }
                    Rectangle().fill(.primary.opacity(0.5)).frame(height: 1)
                    Text("as \(SampleCommit.author(state)), \(SampleCommit.email(state))")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Color(uiColor: .secondarySystemGroupedBackground), in: .rect(cornerRadius: 28))
            .padding(.horizontal, 12)
            Text("studio says: herdr-gpui, fix/relay-retry, asked by Claude")
                .font(.footnote).foregroundStyle(.secondary)
                .padding(.vertical, 14)
        }
        .background(Color(uiColor: .systemGroupedBackground))
    }
}
