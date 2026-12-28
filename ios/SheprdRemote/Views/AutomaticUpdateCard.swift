import SheprdFleetLog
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
    @Environment(\.openURL) private var openURL

    private var isOpen: Bool { opening != .closed }
    private var only: AutomaticUpdate.News? { update.news.count == 1 ? update.news.first : nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            if isOpen { details }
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

    @ViewBuilder private var details: some View {
        ForEach(Array(update.news.enumerated()), id: \.offset) { _, news in
            VStack(alignment: .leading, spacing: 6) {
                if only == nil { Text(news.subject).font(.subheadline.weight(.semibold)) }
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
    }
}

/// An update already delivered, in the prompt's place in the chat.
struct AutomaticPromptCard: View {
    let update: AutomaticUpdate
    let text: String
    @Binding var opening: MessageOpening

    var body: some View {
        AutomaticUpdateCard(update: update, text: text, opening: $opening)
            .background(.tint.opacity(0.1), in: .rect(cornerRadius: 16))
            .contextMenu {
                Button("Copy prompt", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
            }
    }
}
