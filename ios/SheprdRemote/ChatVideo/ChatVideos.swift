import AVFoundation
import Observation
import SheprdRemoteCore
import UIKit

/// One video in one reply.
struct ChatVideoKey: Hashable {
    let pane: PaneKey
    let entry: EntryId
    let video: ChatVideo
}

/// A video found on its computer.
struct ChatClip {
    /// Its Library item, for saving and sharing; none for a published copy.
    let entry: LibraryEntry?
    let size: Int64
    /// None when the computer is too old to send a part of a file: the
    /// video then downloads whole in the file viewer.
    let stream: VideoStream?
}

struct ChatVideoStill {
    let image: UIImage
    let seconds: Double
}

/// Where a video stopped playing, and why.
struct ChatVideoFailure {
    let problem: String
    let seconds: Double
}

/// The videos of the open chats, and the one that plays. The player lives
/// here rather than in its row, so it goes on while the row is scrolled
/// away. One plays at a time.
@MainActor
@Observable
final class ChatVideos {
    static let shared = ChatVideos()

    private(set) var playing: ChatVideoPlayback?
    /// Videos that failed while playing, back on their posters to try again.
    private(set) var failures: [ChatVideoKey: ChatVideoFailure] = [:]
    @ObservationIgnored private var clips: [ChatVideoKey: ChatClip] = [:]
    @ObservationIgnored private var stills: [ChatVideoKey: ChatVideoStill] = [:]

    func playback(_ key: ChatVideoKey) -> ChatVideoPlayback? { playing?.key == key ? playing : nil }

    func knownStill(_ key: ChatVideoKey) -> ChatVideoStill? { stills[key] }

    func knownClip(_ key: ChatVideoKey) -> ChatClip? { clips[key] }

    /// Finds the video on its computer. The Library takes a reply's files in
    /// once the reply is whole, so a video just sent may need a moment.
    func clip(_ key: ChatVideoKey, epoch: UUID?, fleet: Fleet) async throws -> ChatClip {
        if let clip = clips[key] { return clip }
        let device = key.pane.device
        var entry: LibraryEntry?
        let file: VideoFile
        switch key.video.source {
        case let .shared(link):
            file = .shared(link)
        case .sent:
            guard let epoch, let request = key.video.request(pane: key.pane.pane, epoch: epoch, entry: key.entry) else {
                throw ChatVideoError.missing
            }
            let item = try await Self.find { try await fleet.call(device) { try await $0.chatVideo(request, bearer: $1) } }
            guard item.kind == .media, item.author == .agent, item.isVideo else { throw ChatVideoError.missing }
            entry = LibraryEntry(item: item, sources: [device], owner: device)
            file = .library(item.id)
        }
        let streamed = try await fleet.call(device) { try await $0.videoSize(file, bearer: $1) }
        let size = streamed ?? entry?.item.size ?? 0
        let stream = streamed == nil ? nil : VideoStream(name: key.video.name, size: size) { [weak fleet] range in
            guard let fleet else { throw CancellationError() }
            return try await fleet.call(device) { try await $0.videoPart(file, range, of: size, bearer: $1) }
        }
        let clip = ChatClip(entry: entry, size: size, stream: stream)
        clips[key] = clip
        return clip
    }

    private static func find(_ look: () async throws -> LibrarySentItem) async throws -> LibrarySentItem {
        for wait in [1, 2, 4] {
            do {
                return try await look()
            } catch RemoteError.status(404, _) {
                try await Task.sleep(for: .seconds(wait))
            }
        }
        do { return try await look() } catch RemoteError.status(404, _) { throw ChatVideoError.missing }
    }

    /// A frame from early in the video and its length, read from the few
    /// parts of the file that hold them.
    func still(_ key: ChatVideoKey, of clip: ChatClip) async throws -> ChatVideoStill? {
        if let still = stills[key] { return still }
        guard let asset = clip.stream?.asset else { return nil }
        let seconds = try await asset.load(.duration).seconds
        let frames = AVAssetImageGenerator(asset: asset)
        frames.appliesPreferredTrackTransform = true
        frames.maximumSize = CGSize(width: 1200, height: 1200)
        // Any frame near will do, and the nearest whole one costs least. Not
        // the very first, often black.
        frames.requestedTimeToleranceBefore = .positiveInfinity
        frames.requestedTimeToleranceAfter = .positiveInfinity
        let early = seconds.isFinite ? min(seconds * 0.1, 10) : 0
        let frame = try await frames.image(at: CMTime(seconds: early, preferredTimescale: 600)).image
        let still = ChatVideoStill(image: UIImage(cgImage: frame), seconds: seconds.isFinite ? seconds : 0)
        stills[key] = still
        return still
    }

    /// Plays from the start, or from where it failed, in place of whatever
    /// played before.
    func play(_ key: ChatVideoKey, _ stream: VideoStream) {
        stop()
        let playback = ChatVideoPlayback(key: key, stream: stream, from: failures.removeValue(forKey: key)?.seconds ?? 0) {
            [weak self] playback, problem in self?.failed(playback, problem)
        }
        playing = playback
        playback.play()
    }

    /// A failed player cannot go on: the next try finds the file again.
    private func failed(_ playback: ChatVideoPlayback, _ problem: String) {
        guard playing === playback else { return }
        failures[playback.key] = ChatVideoFailure(problem: problem, seconds: playback.seconds)
        clips[playback.key] = nil
        stop()
    }

    /// The microphone or a voice takes over.
    func quiet(for owner: AnyObject) {
        if let playing, playing !== owner { playing.pause() }
    }

    func stop() {
        playing?.close()
        playing = nil
    }

    /// The person left the chat `pane`.
    func leave(_ pane: PaneKey) {
        if playing?.key.pane == pane { stop() }
        clips = clips.filter { $0.key.pane != pane }
        stills = stills.filter { $0.key.pane != pane }
        failures = failures.filter { $0.key.pane != pane }
    }
}

enum ChatVideoError: LocalizedError {
    case missing

    var errorDescription: String? {
        String(localized: "Couldn’t find this video in the computer’s Library.")
    }
}

/// The video that plays: what its row and the full screen show and control.
@MainActor
@Observable
final class ChatVideoPlayback {
    let key: ChatVideoKey
    let player: AVPlayer
    private(set) var seconds = 0.0
    private(set) var length = 0.0
    private(set) var isPlaying = false
    /// Whether it waits for more of the file.
    private(set) var isWaiting = true
    /// Whether the full screen shows it, so the row lets go of the picture.
    var isFullScreen = false

    /// The player item asks the stream for its bytes but does not keep it.
    @ObservationIgnored private let stream: VideoStream
    @ObservationIgnored private var clock: Any?
    @ObservationIgnored private var watches: [NSKeyValueObservation] = []
    @ObservationIgnored private var ended: Task<Void, Never>?
    @ObservationIgnored private var broken: Task<Void, Never>?
    /// Waits for dictation to finish, then plays.
    @ObservationIgnored private var starting: Task<Void, Never>?
    /// Lets go of the sound once a pause lasts.
    @ObservationIgnored private var resting: Task<Void, Never>?
    /// Where to start, until the file is ready to seek.
    @ObservationIgnored private var from: Double?
    @ObservationIgnored private let failed: (ChatVideoPlayback, String) -> Void
    @ObservationIgnored private var scrubbing = false
    @ObservationIgnored private(set) var ownsAudio = false

    init(key: ChatVideoKey, stream: VideoStream, from: Double, failed: @escaping (ChatVideoPlayback, String) -> Void) {
        self.key = key
        self.stream = stream
        self.failed = failed
        self.from = from > 0 ? from : nil
        seconds = from
        let item = AVPlayerItem(asset: stream.asset)
        player = AVPlayer(playerItem: item)
        clock = player.addPeriodicTimeObserver(
            forInterval: CMTime(seconds: 0.25, preferredTimescale: 600), queue: .main
        ) { [weak self] time in
            MainActor.assumeIsolated { self?.reached(time.seconds) }
        }
        watches = [
            player.observe(\.timeControlStatus) { [weak self] _, _ in Task { @MainActor in self?.refresh() } },
            item.observe(\.status) { [weak self] _, _ in Task { @MainActor in self?.refresh() } },
            item.observe(\.duration) { [weak self] _, _ in Task { @MainActor in self?.refresh() } },
        ]
        ended = Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.didPlayToEndTimeNotification, object: item).map({ _ in () }) {
                self?.finished()
            }
        }
        broken = Task { [weak self] in
            for await problem in NotificationCenter.default.notifications(named: AVPlayerItem.failedToPlayToEndTimeNotification, object: item)
                .map({ ($0.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error)?.localizedDescription }) {
                self?.fail(problem)
            }
        }
    }

    func play() {
        guard starting == nil else { return }
        guard Feedback.shared.mustFinish else { return start() }
        starting = Task { [weak self] in
            await Feedback.shared.finishOthers()
            guard let self, !Task.isCancelled else { return }
            starting = nil
            start()
        }
        refresh()
    }

    private func start() {
        takeAudio()
        player.play()
        refresh()
    }

    func pause() {
        starting?.cancel()
        starting = nil
        player.pause()
        releaseAudio()
        refresh()
    }

    func toggle() { isPlaying ? pause() : play() }

    /// Follows the person's finger along the bar, then lands where it lifts.
    func scrub(to target: Double) {
        seconds = target
        seek(target, exactly: false)
    }

    func scrubbing(_ now: Bool) {
        scrubbing = now
        if !now { seek(seconds, exactly: true) }
    }

    func close() {
        starting?.cancel()
        starting = nil
        player.pause()
        if let clock { player.removeTimeObserver(clock) }
        clock = nil
        watches.removeAll()
        ended?.cancel()
        broken?.cancel()
        player.replaceCurrentItem(with: nil)
        releaseAudio()
    }

    private func seek(_ target: Double, exactly: Bool) {
        let slack: CMTime = exactly ? .zero : CMTime(seconds: 2, preferredTimescale: 600)
        player.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: slack, toleranceAfter: slack)
    }

    private func reached(_ now: Double) {
        if !scrubbing, from == nil, now.isFinite { seconds = now }
    }

    private func refresh() {
        guard let item = player.currentItem else { return }
        // The rate asked for: the system's own controls change it too.
        let runs = player.rate != 0
        isPlaying = runs || starting != nil
        isWaiting = item.status == .unknown || player.timeControlStatus == .waitingToPlayAtSpecifiedRate
        if item.duration.seconds.isFinite { length = item.duration.seconds }
        if item.status == .failed { return fail(item.error?.localizedDescription) }
        if item.status == .readyToPlay, let from {
            self.from = nil
            seek(from, exactly: true)
        }
        if runs {
            resting?.cancel()
            resting = nil
            if !ownsAudio { takeAudio() }
        } else if ownsAudio, resting == nil {
            // The system's bar pauses while a finger moves along it.
            resting = Task { [weak self] in
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { return }
                self?.releaseAudio()
            }
        }
    }

    private func fail(_ problem: String?) {
        failed(self, problem ?? String(localized: "This video may use an unsupported format."))
    }

    /// Back at the start, ready to play again.
    private func finished() {
        pause()
        seconds = 0
        seek(0, exactly: true)
    }

    private func takeAudio() {
        if !ownsAudio {
            Feedback.shared.holdAudio(self)
            ownsAudio = true
        }
        // Heard with the ring switch off, as a video the person started.
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .moviePlayback)
        try? session.setActive(true)
    }

    private func releaseAudio() {
        resting?.cancel()
        resting = nil
        guard ownsAudio else { return }
        ownsAudio = false
        Feedback.shared.releaseAudio(self)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}
