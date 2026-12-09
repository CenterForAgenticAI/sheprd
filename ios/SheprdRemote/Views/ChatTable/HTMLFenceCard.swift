import SheprdRemoteCore
import SwiftUI
import UIKit
import WebKit

/// An agent's ```` ```html ```` fence as a card: its title and size,
/// opening full screen on the page (offline, sandboxed) or its source. A
/// fence over `HTMLFence.maxPage` opens on its source only.
struct HTMLFenceCard: View {
    let code: String
    @State private var opened: HTMLFenceTab?

    var body: some View {
        let previewable = HTMLFence.previewable(code)
        let title = HTMLFence.title(code) ?? String(localized: "HTML page")
        HStack(spacing: 12) {
            Button { opened = previewable ? .page : .source } label: {
                HStack(spacing: 12) {
                    Image(systemName: "safari").font(.system(size: 16, weight: .semibold)).foregroundStyle(.tint)
                        .frame(width: 32, height: 32).background(.fill.secondary, in: .rect(cornerRadius: 9))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        Text(previewable ? "HTML page · \(HTMLFence.sizeLabel(code)) · Tap to open"
                            : "HTML · \(HTMLFence.sizeLabel(code)) · Too large to preview")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(previewable ? "Opens the page" : "Shows its source")
            Button("Source", systemImage: "chevron.left.forwardslash.chevron.right") { opened = .source }
                .labelStyle(.iconOnly).buttonStyle(.borderless)
        }
        .padding(12)
        .background(.fill.quaternary, in: .rect(cornerRadius: 14))
        .fullScreenCover(item: $opened) { tab in
            HTMLFenceViewer(title: title, code: code, previewable: previewable, tab: tab)
        }
    }
}

enum HTMLFenceTab: String, Identifiable, CaseIterable {
    case page = "Page"
    case source = "Source"
    var id: Self { self }
}

private struct HTMLFenceViewer: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    let title: String
    let code: String
    let previewable: Bool
    @State var tab: HTMLFenceTab
    @State private var page: WebPage?

    /// A fence that grew past `maxPage` while open only has its source.
    private var shown: HTMLFenceTab { previewable ? tab : .source }

    var body: some View {
        NavigationStack {
            Group {
                switch shown {
                case .page:
                    if let page {
                        WebView(page).overlay(alignment: .top) {
                            ProgressView(value: page.estimatedProgress).progressViewStyle(.linear)
                                .opacity(page.isLoading ? 1 : 0)
                        }
                    } else {
                        ProgressView()
                    }
                case .source:
                    HTMLSourceText(text: code).ignoresSafeArea(edges: .bottom)
                }
            }
            .navigationTitle(Text(verbatim: title))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button("Copy", systemImage: "doc.on.doc") {
                        UIPasteboard.general.string = code
                        UINotificationFeedbackGenerator().notificationOccurred(.success)
                    }
                }
                if previewable {
                    ToolbarItem(placement: .principal) {
                        Picker("View", selection: $tab) {
                            ForEach(HTMLFenceTab.allCases) { Text(LocalizedStringKey($0.rawValue)).tag($0) }
                        }
                        .pickerStyle(.segmented).fixedSize()
                    }
                }
            }
        }
        .task(id: shown) { if shown == .page { open() } }
        // A fence still streaming grows while open: show the page as it is now.
        .onChange(of: code) { if previewable, let page { load(page) } }
    }

    /// The page with scripts but no network, WebRTC, or storage. Only a link the
    /// user taps opens outside, as the chat opens them.
    private func open() {
        guard page == nil else { return }
        var configuration = WebPage.Configuration()
        configuration.websiteDataStore = .nonPersistent()
        // In every frame too, as a page can make a blank frame and use its WebRTC.
        configuration.userContentController.addUserScript(
            WKUserScript(source: HTMLFence.offlineScript, injectionTime: .atDocumentStart, forMainFrameOnly: false)
        )
        let outside = HTMLFenceOutside()
        outside.open = { openURL($0) }
        let made = WebPage(configuration: configuration, navigationDecider: HTMLFenceDecider(outside: outside))
        page = made
        load(made)
    }

    private func load(_ page: WebPage) {
        _ = page.load(html: HTMLFence.sandboxed(code))
    }
}

@MainActor
private final class HTMLFenceOutside {
    var open: ((URL) -> Void)?
}

/// Lets only the page itself load. A tapped web link opens outside it;
/// a navigation a script starts is dropped.
private struct HTMLFenceDecider: WebPage.NavigationDeciding {
    let outside: HTMLFenceOutside

    func decidePolicy(for action: WebPage.NavigationAction, preferences: inout WebPage.NavigationPreferences) async -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        switch url.scheme?.lowercased() {
        case "about":
            return .allow
        case "http", "https":
            if action.navigationType == .linkActivated, action.target?.isMainFrame ?? true { outside.open?(url) }
            return .cancel
        default:
            return .cancel
        }
    }
}

/// A long source read fast: UIKit's text view, selectable, not editable.
private struct HTMLSourceText: UIViewRepresentable {
    let text: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
        view.textContainerInset = UIEdgeInsets(top: 12, left: 8, bottom: 12, right: 8)
        view.text = text
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        if view.text != text { view.text = text }
    }
}
