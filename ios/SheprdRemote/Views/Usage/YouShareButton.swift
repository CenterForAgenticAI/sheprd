import LinkPresentation
import SheprdRemoteCore
import SwiftUI
import UIKit

/// Shares the You page as the card the computer draws, with a line of text,
/// through the system share sheet, so X gets the image attached. The button
/// shows progress on the tap, the sheet opens once the card is read, and a
/// failure leaves a short note under it; the page stays usable throughout.
struct YouShareButton: View {
    let device: String
    let summary: YouSummary

    @Environment(AppModel.self) private var model
    @State private var anchor = ShareAnchor()
    @State private var reading = false
    @State private var error: String?
    /// Computers whose Sheprd draws no card yet (they answer 404).
    @State private var tooOld: Set<String> = []

    var body: some View {
        if tooOld.contains(device) {
            Label("Update Sheprd on this computer to share this page.", systemImage: "arrow.down.circle")
                .font(.footnote)
                .foregroundStyle(.secondary)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                Button(action: share) {
                    HStack(spacing: 6) {
                        if reading {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "square.and.arrow.up")
                        }
                        Text(reading ? "Preparing card…" : "Share on X")
                    }
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .disabled(reading)
                .background(ShareAnchorView(anchor: anchor))
                .accessibilityHint("Shares a card of this range")
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func share() {
        guard !reading else { return }
        reading = true
        error = nil
        let summary = summary
        let device = device
        Task {
            defer { reading = false }
            do {
                let data = try await card(device: device, range: summary.range)
                guard let image = UIImage(data: data) else {
                    error = "The card could not be read."
                    return
                }
                anchor.present(items: [ShareCardItem(image: image), YouFormat.shareText(summary)])
            } catch RemoteError.status(404, _) {
                tooOld.insert(device)
            } catch is CancellationError {
                // The page went away; nothing to share.
            } catch {
                self.error = "Could not make the card: \(error.localizedDescription)"
            }
        }
    }

    /// The card PNG: the bundled demo card for a demo computer, else the
    /// one the computer draws for the range.
    private func card(device: String, range: YouSummary.Range) async throws -> Data {
        if DemoFleet.owns(device) {
            guard let url = Bundle.main.url(forResource: "you-card-demo", withExtension: "png") else {
                throw CocoaError(.fileNoSuchFile)
            }
            return try Data(contentsOf: url)
        }
        let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
        return try await model.fleet.call(device) { client, token in
            try await client.youCard(range, offsetMinutes: offsetMinutes, bearer: token)
        }
    }
}

/// The button's view, for the share sheet to present from and, on iPad, to
/// point its popover at.
@MainActor
final class ShareAnchor {
    fileprivate weak var view: UIView?

    func present(items: [Any]) {
        guard let view, var top = view.window?.rootViewController else { return }
        while let presented = top.presentedViewController, !presented.isBeingDismissed { top = presented }
        let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = view
            popover.sourceRect = view.bounds
        }
        top.present(sheet, animated: true)
    }
}

private struct ShareAnchorView: UIViewRepresentable {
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
private final class ShareCardItem: NSObject, UIActivityItemSource {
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
