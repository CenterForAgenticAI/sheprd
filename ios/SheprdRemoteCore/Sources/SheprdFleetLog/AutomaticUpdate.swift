import Foundation
import Synchronization

/// A prompt Sheprd itself sent to wake the agent: news of a watched pull
/// request, a report from a chat this one started, the CPU, memory, or
/// disk space it waited for, or the automatic move its agent asked for.
/// `sheprd-fleet-ffi`
/// (`crates/sheprd-fleet-ffi/src/automatic.rs`) reads it with the desktop's
/// own reader, so the phone never shows one as the person's words.
public struct AutomaticUpdate: Decodable, Equatable, Sendable {
    public enum Kind: String, Decodable, Sendable {
        case pullRequests = "pull_requests"
        case workers
        case cpu
        case memory
        case disk
        case move
    }

    /// What it says of one pull request, worker, the computer, or a move.
    public struct News: Decodable, Equatable, Sendable {
        public let subject: String
        public let url: String?
        public let items: [String]

        public init(subject: String, url: String?, items: [String]) {
            self.subject = subject
            self.url = url
            self.items = items
        }
    }

    public let kind: Kind
    /// The news on one line, when it tells some.
    public let headline: String?
    public let news: [News]

    public init(kind: Kind, headline: String?, news: [News]) {
        self.kind = kind
        self.headline = headline
        self.news = news
    }

    public var name: String {
        switch kind {
        case .pullRequests: "Pull request update"
        case .workers: "Agent report"
        case .cpu: "CPU update"
        case .memory: "Memory update"
        case .disk: "Disk space update"
        case .move: "Move update"
        }
    }
    public var url: URL? { news.lazy.compactMap(\.url).first.flatMap(URL.init(string:)) }

    /// The update `text` is, or nil: then it shows as it is written. Kept,
    /// as rows ask again each time the chat changes.
    public static func of(_ text: String) -> AutomaticUpdate? {
        // Every update opens so, which spares the library every other prompt.
        guard text.hasPrefix("Automatic update from Sheprd") else { return nil }
        if let kept = cache.withLock({ $0[text] }) { return kept }
        guard let data = try? FleetLogFFI.call(Request(text: text)),
              let update = try? JSONDecoder().decode(Answer.self, from: data).update
        else { return nil }
        cache.withLock {
            if $0.count >= maxKept { $0.removeAll() }
            $0[text] = update
        }
        return update
    }

    private static let maxKept = 64
    private static let cache = Mutex([String: AutomaticUpdate]())

    private struct Request: Encodable {
        var call = "automatic"
        let text: String
    }

    private struct Answer: Decodable {
        let update: AutomaticUpdate?
    }
}
