import LinkPresentation
import SheprdRemoteCore
import SwiftUI
import UIKit

/// The Usage screen's Share on X button, on every tab: opens the design
/// picker at once for the picked computer and the You range, which reads
/// the summary and the cards it still lacks. Disabled with no computer
/// picked or while it is offline.
struct YouShareButton: View {
    let computer: Computer?
    let range: YouSummary.Range

    @Environment(AppModel.self) private var model
    @State private var picking = false

    var body: some View {
        Button {
            picking = true
        } label: {
            Image(systemName: "square.and.arrow.up")
        }
        .disabled(!online)
        .accessibilityLabel("Share on X")
        .accessibilityHint("Shares a card of your use of Sheprd")
        .task(id: online) { followLaunchArgument() }
        .sheet(isPresented: $picking) {
            if let computer {
                YouShareSheet(device: computer.device, range: range)
            }
        }
    }

    /// `-usageShare YES` opens the picker once a computer is picked, for
    /// screenshots.
    private func followLaunchArgument() {
        #if DEBUG
        guard !Self.launchShareFollowed, online, UserDefaults.standard.bool(forKey: "usageShare") else { return }
        Self.launchShareFollowed = true
        picking = true
        #endif
    }

    #if DEBUG
    @MainActor private static var launchShareFollowed = false
    #endif

    private var online: Bool {
        computer.map { ProviderUsageCache.isOnline($0, in: model) } ?? false
    }
}

/// The button's view, for the share sheet to present from and, on iPad, to
/// point its popover at.
@MainActor
final class ShareAnchor {
    fileprivate weak var view: UIView?

    /// Presents the share sheet over whatever shows; `completed` runs once
    /// the person shared, not when they cancel.
    func present(items: [Any], completed: (@MainActor () -> Void)? = nil) {
        guard let view, var top = view.window?.rootViewController else { return }
        while let presented = top.presentedViewController, !presented.isBeingDismissed { top = presented }
        let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
        sheet.completionWithItemsHandler = { _, done, _, _ in
            if done { MainActor.assumeIsolated { completed?() } }
        }
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = view
            popover.sourceRect = view.bounds
        }
        top.present(sheet, animated: true)
    }
}

struct ShareAnchorView: UIViewRepresentable {
    let anchor: ShareAnchor

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        anchor.view = view
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        anchor.view = view
    }
}

/// The card as a share item, previewed at the top of the sheet as the card
/// rather than as the text that goes with it.
final class ShareCardItem: NSObject, UIActivityItemSource {
    let image: UIImage

    init(image: UIImage) {
        self.image = image
    }

    func activityViewControllerPlaceholderItem(_ controller: UIActivityViewController) -> Any { image }

    func activityViewController(_ controller: UIActivityViewController, itemForActivityType type: UIActivity.ActivityType?) -> Any? {
        image
    }

    func activityViewControllerLinkMetadata(_ controller: UIActivityViewController) -> LPLinkMetadata? {
        let metadata = LPLinkMetadata()
        metadata.title = "My Sheprd card"
        metadata.imageProvider = NSItemProvider(object: image)
        return metadata
    }
}
