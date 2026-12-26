import CoreTransferable
import ImageIO
import SheprdRemoteCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A picture ready to draw: a still, and for a GIF or another format that
/// moves, the file its frames are read from as they play.
struct DecodedPicture: Sendable {
    let image: UIImage
    /// The file, when it holds more than one frame.
    let animation: Data?

    init?(data: Data) {
        guard let image = UIImage(data: data) else { return nil }
        self.image = image
        animation = Self.moves(data) ? data : nil
    }

    init(image: UIImage, animation: Data? = nil) {
        self.image = image
        self.animation = animation
    }

    /// The same picture with its still decompressed; call off the main thread.
    func prepared() -> Self {
        Self(image: image.preparingForDisplay() ?? image, animation: animation)
    }

    /// The bytes it holds once drawn: its file, and four a pixel, which a
    /// small, highly compressed file says nothing of.
    var memory: Int {
        let pixels = image.size.width * image.scale * image.size.height * image.scale
        return (animation?.count ?? 0) + Int(pixels) * 4
    }

    private static func moves(_ data: Data) -> Bool {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let name = CGImageSourceGetType(source) as String?, let type = UTType(name),
              [.gif, .png, .webP].contains(type) else { return false }
        return CGImageSourceGetCount(source) > 1
    }

    // MARK: Chat rows

    private final class Box {
        let picture: DecodedPicture
        init(_ picture: DecodedPicture) { self.picture = picture }
    }

    /// Rows are built again as the chat changes and scrolls: reusing what
    /// one decoded saves the work and leaves its animation running.
    @MainActor private static let rows: NSCache<NSString, Box> = {
        let cache = NSCache<NSString, Box>()
        cache.totalCostLimit = 96 * 1024 * 1024
        return cache
    }()

    /// The picture of a chat row, decoded now so the row has its height.
    @MainActor
    static func row(_ image: ChatImage) -> DecodedPicture? {
        let key = image.data as NSString
        if let known = rows.object(forKey: key) { return known.picture }
        guard let data = Data(base64Encoded: image.data), let picture = DecodedPicture(data: data) else { return nil }
        rows.setObject(Box(picture), forKey: key, cost: image.data.utf8.count + picture.memory)
        return picture
    }
}

/// An animated picture to share as the file it is: shared as an `Image`, it
/// would arrive as a still.
struct SharedAnimation: Transferable {
    let data: Data

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .gif) { $0.data }
    }

    init?(_ picture: DecodedPicture) {
        guard let data = picture.animation, data.starts(with: Data("GIF8".utf8)) else { return nil }
        self.data = data
    }
}

/// Says a picture is a GIF, over its corner.
struct PictureTypeBadge: View {
    let mimeType: String

    var body: some View {
        if PictureType.label(mimeType) == "GIF" {
            Pill(text: "GIF", solid: .black.opacity(0.65), look: .filled)
                .padding(Tokens.Space.s)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}

/// Draws an animated picture over the still it covers, for as long as it is
/// on screen.
struct AnimatedPicture: UIViewRepresentable {
    let picture: DecodedPicture
    @Environment(\.accessibilityPlayAnimatedImages) private var plays

    func makeUIView(context: Context) -> LoopingImageView {
        let view = LoopingImageView(frame: .zero)
        view.contentMode = .scaleAspectFit
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: LoopingImageView, context: Context) {
        view.show(picture, plays: plays)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: LoopingImageView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions(by: picture.image.size)
    }
}

/// An image view that plays a picture's frames without end, whatever repeat
/// count the file gives. ImageIO decodes each frame when it is due, so a
/// long GIF never sits in memory whole. It plays only while in a window.
class LoopingImageView: UIImageView {
    /// Tells one run's frames from those of a run since stopped.
    private final class Run {
        var stopped = false
    }

    private var still: UIImage?
    private var animation: Data?
    private var plays = true
    private var run: Run?

    var isPlaying: Bool { run != nil }

    /// Shows `picture`; the one already shown keeps playing where it is.
    func show(_ picture: DecodedPicture, plays: Bool) {
        let same = still === picture.image
        guard !same || self.plays != plays else { return }
        self.plays = plays
        stop()
        // Paused, the same picture holds the frame it is on.
        if !same {
            still = picture.image
            animation = picture.animation
            image = picture.image
        }
        startIfShown()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { stop() } else { startIfShown() }
    }

    private func stop() {
        run?.stopped = true
        run = nil
    }

    private func startIfShown() {
        guard run == nil, plays, window != nil, let animation else { return }
        let run = Run()
        let options = [kCGImageAnimationLoopCount: Double.infinity] as CFDictionary
        // ImageIO calls back on the main queue.
        let status = CGAnimateImageDataWithBlock(animation as CFData, options) { [weak self] _, frame, stop in
            MainActor.assumeIsolated {
                guard let self, !run.stopped else {
                    stop.pointee = true
                    return
                }
                self.image = UIImage(cgImage: frame)
            }
        }
        // A format it cannot play stays the still.
        if status == noErr { self.run = run }
    }
}
