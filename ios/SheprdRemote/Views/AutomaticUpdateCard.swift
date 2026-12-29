import SheprdFleetLog
import SheprdRemoteCore
import SwiftUI
import UIKit

/// How far a message above or in the chat is opened.
enum MessageOpening: Hashable {
    case closed, open
    /// An update shows the whole text too.
    case full
}

/// An update Sheprd sent, as Android `AutomaticUpdateContent` does: its
/// news on the header, opening in place to a line for each thing new, the
/// pull request, and the whole text the agent gets.
struct AutomaticUpdateCard: View {
    let update: AutomaticUpdate
    let text: String
    @Binding var opening: MessageOpening

    private var isOpen: Bool { opening != .closed }
    private var only: AutomaticUpdate.News? { update.news.count == 1 ? update.news.first : nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if isOpen { AutomaticUpdateDetails(update: update, text: text, opening: $opening) }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var symbol: String {
        switch update.kind {
        case .pullRequests: "arrow.triangle.pull"
        case .workers: "arrow.triangle.branch"
        case .cpu: "cpu"
        case .memory: "memorychip"
        case .disk: "internaldrive"
        case .move: "arrow.left.arrow.right"
        case .other: "bell"
        }
    }

    private var header: some View {
        Button {
            opening = isOpen ? .closed : .open
        } label: {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .foregroundStyle(.tint)
                    .accessibilityLabel(update.name)
                Text((isOpen ? only?.subject : update.headline) ?? update.name)
                    .fontWeight(.semibold)
                    .lineLimit(isOpen ? nil : 2)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: isOpen ? "chevron.up" : "chevron.down")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .frame(minHeight: 32)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(isOpen ? "Expanded" : "Collapsed")
    }
}

/// What an opened update tells: a line for each thing new, the pull
/// request, and the whole text the agent gets.
struct AutomaticUpdateDetails: View {
    let update: AutomaticUpdate
    let text: String
    @Binding var opening: MessageOpening
    /// Names its one subject too, where nothing above does.
    var named = false
    /// The updates gathered under this one, and whether they show.
    var run: (earlier: Int, isOpen: Binding<Bool>)?
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 10) { details }
    }

    @ViewBuilder private var details: some View {
        ForEach(Array(update.news.enumerated()), id: \.offset) { _, news in
            VStack(alignment: .leading, spacing: 6) {
                if named || update.news.count > 1 { Text(news.subject).font(.subheadline.weight(.semibold)) }
                ForEach(Array(news.items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Circle().fill(.tint).frame(width: 6, height: 6)
                        Text(item).font(.subheadline)
                    }
                }
            }
        }
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { buttons }
            VStack(alignment: .leading, spacing: 8) { buttons }
        }
        if opening == .full {
            Text(text).font(.caption).textSelection(.enabled)
        }
        Text("Sent by Sheprd").font(.caption).foregroundStyle(.secondary)
    }

    @ViewBuilder private var buttons: some View {
        if let url = update.url {
            Button("Open pull request") { openURL(url) }.buttonStyle(ActionPillStyle(primary: true))
        }
        Button(opening == .full ? "Hide full text" : "Full text") {
            opening = opening == .full ? .open : .full
        }
        .buttonStyle(ActionPillStyle(primary: false))
        if let run {
            Button(run.isOpen.wrappedValue ? "Hide \(run.earlier) earlier" : "Show \(run.earlier) earlier") {
                run.isOpen.wrappedValue.toggle()
            }
            .buttonStyle(ActionPillStyle(primary: false))
        }
    }
}

/// The line a turn an update woke starts with, as Android
/// `AutomaticUpdateLine` draws it: a rule with the news and its time in it.
/// It opens in place to what the update tells.
struct AutomaticUpdateLine: View {
    let line: UpdateLine
    let update: AutomaticUpdate?
    let text: String
    @Binding var opening: MessageOpening
    /// Whether the updates gathered under it show; nil when it has none.
    var run: Binding<Bool>?

    private var isOpen: Bool { opening != .closed }

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.m) {
            Button {
                opening = isOpen ? .closed : .open
            } label: {
                HStack(spacing: Tokens.Space.m) {
                    rule
                    HStack(spacing: Tokens.Space.s) {
                        Image(systemName: line.digest.symbol)
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(line.digest.color)
                            .accessibilityHidden(true)
                        Text(line.digest.text)
                            .foregroundStyle(line.digest.mark == .failed ? line.digest.color : Color.primary.opacity(0.8))
                            .lineLimit(isOpen ? nil : 2)
                        if let time = line.time() {
                            Text("· \(time)").foregroundStyle(.secondary).fixedSize()
                        }
                    }
                    .layoutPriority(1)
                    rule
                }
                .font(.footnote.monospacedDigit())
                .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("update-line")
            .accessibilityValue(isOpen ? "Expanded" : "Collapsed")
            .contextMenu {
                Button("Copy prompt", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
            }
            if isOpen, let update {
                AutomaticUpdateDetails(update: update, text: text, opening: $opening, named: true,
                                       run: run.map { (line.earlier, $0) })
            }
        }
    }

    private var rule: some View {
        Rectangle().fill(Color(uiColor: .separator))
            .frame(minWidth: Tokens.Space.l, maxWidth: .infinity)
            .frame(height: 1)
    }
}

extension UpdateDigest {
    /// The ink of its symbol, and of the words of a failure.
    var color: Color {
        switch mark {
        case .passed: Tokens.ToneInk.ready
        case .failed: Tokens.ToneInk.attention
        case .note: .accentColor
        }
    }
}
