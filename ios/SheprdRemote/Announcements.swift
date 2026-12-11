import Foundation
import Observation
import OSLog
import SheprdFleetLog

/// The maintainer's one message for every Sheprd user, pinned at the top
/// of Home until the person closes it (`https://sheprd.org/announcements.json`).
///
/// It is fetched on launch and each time the app comes to the front, at
/// most once an hour, off the main actor. Anything that goes wrong, from
/// the network to a missing or stale signature, shows nothing and is only
/// logged. The newest serial accepted and the closed ids are kept between
/// launches (`AnnouncementMemory`).
@MainActor
@Observable
final class Announcements {
    /// The message Home shows, if any.
    private(set) var shown: Announcement.Message?
    /// The message just closed, which the toast offers to bring back.
    private(set) var closed: Announcement.Message?

    @ObservationIgnored private(set) var memory: AnnouncementMemory
    @ObservationIgnored private var lastFetch: Date?
    @ObservationIgnored private var fetching = false
    @ObservationIgnored private let defaults: UserDefaults
    /// The demo shows a fixed sample and keeps nothing.
    @ObservationIgnored private let demo: Bool

    static let memoryKey = "announcementMemory"
    /// The least time between two fetches.
    static let interval: TimeInterval = 60 * 60
    private static let log = Logger(subsystem: "so.pen.herdr.remote", category: "announcements")

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        // `-demo YES`: a fixed message, without the network, for screenshots.
        demo = defaults.bool(forKey: "demo")
        memory = defaults.data(forKey: Self.memoryKey)
            .flatMap { try? JSONDecoder().decode(AnnouncementMemory.self, from: $0) } ?? AnnouncementMemory()
    }

    /// Whether a fetch is due, an hour after the last.
    static func due(last: Date?, now: Date) -> Bool {
        last.map { now.timeIntervalSince($0) >= interval } ?? true
    }

    /// Fetches the file again if an hour has passed; the app calls it on
    /// launch and each time it comes to the front.
    func refresh(now: Date = .now) {
        if demo {
            if shown == nil, closed == nil { shown = Self.sample }
            return
        }
        guard !fetching, Self.due(last: lastFetch, now: now) else { return }
        fetching = true
        lastFetch = now
        let memory = memory
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        Task.detached(priority: .utility) { [weak self] in
            let result: Result<Announcement, any Error>
            do {
                result = try await .success(AnnouncementDownload.fetch(memory: memory, version: version))
            } catch {
                result = .failure(error)
            }
            await self?.received(result)
        }
    }

    /// Takes a fetch's outcome: a newer serial is kept, and the message is
    /// shown unless closed meanwhile. A failure shows nothing.
    func received(_ result: Result<Announcement, any Error>) {
        fetching = false
        switch result {
        case let .success(answer):
            memory.accept(serial: answer.serial)
            save()
            shown = answer.message.flatMap { memory.dismissed.contains($0.id) ? nil : $0 }
        case let .failure(error):
            Self.log.info("No announcement: \(String(describing: error), privacy: .public)")
            shown = nil
        }
    }

    /// Closes the message shown, keeping its id, so the toast can undo it.
    func close() {
        guard let message = shown else { return }
        memory.dismiss(message.id)
        save()
        shown = nil
        closed = message
    }

    /// Brings back the message just closed.
    func undo() {
        guard let message = closed else { return }
        memory.undo(message.id)
        save()
        closed = nil
        shown = message
    }

    /// Puts the toast away, leaving the message closed.
    func forgetClosed() {
        closed = nil
    }

    private func save() {
        guard !demo, let data = try? JSONEncoder().encode(memory) else { return }
        defaults.set(data, forKey: Self.memoryKey)
    }

    /// The demo's message. `-announcementLevel warning|critical` picks
    /// another level, for screenshots of each.
    static var sample: Announcement.Message {
        let level = UserDefaults.standard.string(forKey: "announcementLevel")
            .flatMap(Announcement.Message.Level.init(rawValue:)) ?? .info
        return Announcement.Message(
            id: "demo-\(level.rawValue)", level: level, title: "Sheprd 20261209.1 is out",
            body: "Herdr 2 tabs now survive closing a workspace, and Windows updates install again.",
            link: Announcement.Message.Link(label: "Release notes", url: "https://github.com/sheprd-labs/sheprd/releases"), published: 1_796_000_000
        )
    }
}

/// Downloads the announcements and both signatures from sheprd.org, as the
/// relay list is (`PublicRelayDownload`), and has Rust check them.
enum AnnouncementDownload {
    /// Runs outside the UI actor. A missing signature counts as absent;
    /// either one can vouch for the file.
    static func fetch(memory: AnnouncementMemory, version: String) async throws -> Announcement {
        let session = PublicRelayDownload.session()
        defer { session.invalidateAndCancel() }
        async let pgp = try? PublicRelayDownload.download("announcements.json.asc", limit: 16 * 1024, session: session)
        async let ed = try? PublicRelayDownload.download("announcements.json.sig", limit: 64, session: session)
        let file = try await PublicRelayDownload.download("announcements.json", limit: 64 * 1024, session: session)
        return try await Announcement.current(
            file, openpgp: pgp, ed25519: ed, now: UInt64(max(0, Date().timeIntervalSince1970)),
            memory: memory, version: version
        )
    }
}
