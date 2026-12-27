import AVKit
import SheprdRemoteCore
import SwiftUI
import UIKit

/// A video an agent sent, in its reply: a poster until tapped, then the
/// player in its place.
struct ChatVideoCard: View {
    let key: ChatVideoKey
    let epoch: UUID?

    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @State private var clip: ChatClip?
    @State private var still: ChatVideoStill?
    @State private var problem: String?
    @State private var opening = false
    @State private var opened: LibraryOpening?

    private var videos: ChatVideos { .shared }

    var body: some View {
        let still = still ?? videos.knownStill(key)
        let clip = clip ?? videos.knownClip(key)
        Group {
            if let playback = videos.playback(key) {
                PlayingVideo(playback: playback, still: still)
            } else {
                VideoPosterCard(
                    title: key.video.title, detail: key.video.detail, size: clip?.size, image: still?.image,
                    length: still?.seconds, opening: opening, problem: opening ? nil : problem ?? videos.failures[key]?.problem
                ) { opening = true }
            }
        }
        .contextMenu {
            Button("Save or Share…", systemImage: "square.and.arrow.up") { if let clip { openFile(clip) } }
                .disabled(clip == nil)
        }
        .task(id: key) { await load() }
        .task(id: opening) {
            guard opening else { return }
            defer { opening = false }
            await play()
        }
        .opensLibrary($opened)
    }

    /// The poster is a nicety: what keeps it away shows only on a tap.
    private func load() async {
        guard videos.knownStill(key) == nil, let found = try? await videos.clip(key, epoch: epoch, fleet: model.fleet) else { return }
        clip = found
        still = try? await videos.still(key, of: found)
    }

    private func play() async {
        problem = nil
        do {
            let found = try await videos.clip(key, epoch: epoch, fleet: model.fleet)
            try Task.checkCancellation()
            clip = found
            if let stream = found.stream { videos.play(key, stream) } else { openFile(found) }
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    /// The viewer that downloads the whole file, to keep or send it.
    private func openFile(_ clip: ChatClip) {
        videos.playback(key)?.pause()
        if let entry = clip.entry {
            opened = LibraryOpening(entry: entry)
        } else if case let .shared(link) = key.video.source, let url = URL(string: "sheprd://file/\(link.id)") {
            openURL(url)
        }
    }
}

private struct PlayingVideo: View {
    @Bindable var playback: ChatVideoPlayback
    let still: ChatVideoStill?

    var body: some View {
        VideoPlayerCard(
            title: playback.key.video.title, ratio: VideoCardShape.ratio(still?.image.size),
            seconds: playback.seconds, length: playback.length > 0 ? playback.length : still?.seconds ?? 0,
            playing: playback.isPlaying, waiting: playback.isWaiting && playback.isPlaying,
            toggle: { playback.toggle() }, scrub: { playback.scrub(to: $0) }, scrubbing: { playback.scrubbing($0) },
            expand: { playback.isFullScreen = true }
        ) {
            if let still, playback.seconds == 0 { Image(uiImage: still.image).resizable().scaledToFit() }
            MoviePicture(player: playback.isFullScreen ? nil : playback.player)
        }
        .fullScreenCover(isPresented: $playback.isFullScreen) { FullScreenVideo(playback: playback) }
    }
}

/// The picture of a player, without controls.
private struct MoviePicture: UIViewRepresentable {
    let player: AVPlayer?

    final class Screen: UIView {
        override static var layerClass: AnyClass { AVPlayerLayer.self }
        var movie: AVPlayerLayer? { layer as? AVPlayerLayer }
    }

    func makeUIView(context: Context) -> Screen {
        let screen = Screen()
        screen.isUserInteractionEnabled = false
        screen.movie?.videoGravity = .resizeAspect
        return screen
    }

    func updateUIView(_ screen: Screen, context: Context) {
        if screen.movie?.player !== player { screen.movie?.player = player }
    }

    static func dismantleUIView(_ screen: Screen, coordinator: ()) { screen.movie?.player = nil }
}

/// The same player with the system's controls. Closing it goes on in the chat.
private struct FullScreenVideo: View {
    let playback: ChatVideoPlayback
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            SystemPlayer(player: playback.player)
                .ignoresSafeArea(edges: .bottom)
                .background(.black)
                .navigationTitle(Text(verbatim: playback.key.video.title))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
        }
        // White on the black around the picture, whatever the app's look.
        .environment(\.colorScheme, .dark)
    }
}

private struct SystemPlayer: UIViewControllerRepresentable {
    let player: AVPlayer

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = player
        return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {}

    static func dismantleUIViewController(_ controller: AVPlayerViewController, coordinator: ()) { controller.player = nil }
}
