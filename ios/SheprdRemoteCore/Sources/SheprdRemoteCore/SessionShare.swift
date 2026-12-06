import Foundation

/// Read-only session sharing, as a computer's daemon offers it at
/// `/api/v2/chat/{pane}/share` (`web::share`), the same host service as the
/// desktop's Share this session dialog (`docs/session-sharing/`).
public enum SessionShare {
    /// How much of the conversation guests see.
    public enum History: String, Codable, CaseIterable, Sendable {
        case fromNow = "from_now"
        case all
    }

    /// The image a link shows where it is posted.
    public enum Card: String, Codable, CaseIterable, Sendable {
        case none
        case activity
        case transcript
    }

    /// The lengths the desktop offers, in seconds.
    public static let lifetimes: [Int] = [15 * 60, 60 * 60, 6 * 60 * 60, 12 * 60 * 60]

    /// How long a previewed card token stays usable before the client refreshes it.
    /// The daemon holds approved tokens for 15 minutes; refreshing a minute early
    /// avoids submitting a token that expires in transit.
    public static let cardTokenLifetime: TimeInterval = 14 * 60

    /// Tracks a single-use, time-limited card token returned by a preview.
    public struct CardApproval: Equatable, Sendable {
        public let token: String
        public let fetchedAt: Date
        public var consumed: Bool

        public init(token: String, fetchedAt: Date, consumed: Bool = false) {
            self.token = token
            self.fetchedAt = fetchedAt
            self.consumed = consumed
        }

        /// The token to send when creating a share, or `nil` once it has been
        /// consumed or aged past `SessionShare.cardTokenLifetime`.
        public func usableToken(at now: Date = .now) -> String? {
            guard !consumed, !token.isEmpty,
                  now.timeIntervalSince(fetchedAt) < SessionShare.cardTokenLifetime else {
                return nil
            }
            return token
        }
    }

    /// What the person chose for a share, sent for its preview and to create it.
    public struct Choice: Codable, Equatable, Sendable {
        public var history: History
        public var includeTools: Bool
        public var card: Card
        public var lifetimeSecs: Int
        /// The previewed card to publish, named by its preview.
        public var cardToken: String?

        public init(history: History = .fromNow, includeTools: Bool = false, card: Card = .none,
                    lifetimeSecs: Int = 60 * 60, cardToken: String? = nil) {
            self.history = history
            self.includeTools = includeTools
            self.card = card
            self.lifetimeSecs = lifetimeSecs
            self.cardToken = cardToken
        }

        enum CodingKeys: String, CodingKey {
            case history, card
            case includeTools = "include_tools"
            case lifetimeSecs = "lifetime_secs"
            case cardToken = "card_token"
        }
    }

    /// One active share; never carries its link.
    public struct Summary: Codable, Equatable, Identifiable, Sendable {
        public let share: UUID
        public let pane: String
        public let history: History
        public let includeTools: Bool
        public let createdMs: UInt64
        public let expiresMs: UInt64
        public let relay: String
        public let card: Card
        /// Guests reading it now.
        public let viewers: Int

        public var id: UUID { share }
        public var expires: Date { Date(timeIntervalSince1970: Double(expiresMs) / 1000) }

        public init(share: UUID, pane: String, history: History, includeTools: Bool, createdMs: UInt64,
                    expiresMs: UInt64, relay: String, card: Card, viewers: Int) {
            self.share = share
            self.pane = pane
            self.history = history
            self.includeTools = includeTools
            self.createdMs = createdMs
            self.expiresMs = expiresMs
            self.relay = relay
            self.card = card
            self.viewers = viewers
        }

        enum CodingKeys: String, CodingKey {
            case share, pane, history, relay, card, viewers
            case includeTools = "include_tools"
            case createdMs = "created_ms"
            case expiresMs = "expires_ms"
        }

        public init(from decoder: Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            share = try values.decode(UUID.self, forKey: .share)
            pane = try values.decode(String.self, forKey: .pane)
            history = try values.decode(History.self, forKey: .history)
            includeTools = try values.decode(Bool.self, forKey: .includeTools)
            createdMs = try values.decode(UInt64.self, forKey: .createdMs)
            expiresMs = try values.decode(UInt64.self, forKey: .expiresMs)
            relay = try values.decode(String.self, forKey: .relay)
            card = try values.decodeIfPresent(Card.self, forKey: .card) ?? .none
            viewers = try values.decodeIfPresent(Int.self, forKey: .viewers) ?? 0
        }
    }

    /// What the share screen opens with.
    public struct Overview: Codable, Equatable, Sendable {
        /// The relay a new link would use; `nil` when none is set.
        public let relay: String?
        public let active: [Summary]

        public init(relay: String?, active: [Summary]) {
            self.relay = relay
            self.active = active
        }
    }

    /// One message a guest would see.
    public struct PreviewEntry: Codable, Equatable, Sendable {
        public enum Role: String, Codable, Sendable { case agent, tool, user }
        public let role: Role
        public let text: String
    }

    /// The link-preview image, drawn by the computer.
    public struct CardImage: Codable, Equatable, Sendable {
        /// The PNG, in standard base64.
        public let png: String
        public let width: Int
        public let height: Int
        /// Names this exact image for the create request.
        public let token: String?

        public var data: Data? { Data(base64Encoded: png) }
    }

    /// Exactly what a guest would see under a choice.
    public struct Preview: Codable, Equatable, Sendable {
        public let entries: [PreviewEntry]
        public let truncated: Bool
        public let totalEntries: Int
        public let card: CardImage?

        enum CodingKeys: String, CodingKey {
            case entries, truncated, card
            case totalEntries = "total_entries"
        }
    }

    /// A new share and its one-time link.
    public struct Created: Codable, Equatable, Sendable {
        public let share: Summary
        public let grant: UUID
        public let link: String
    }
}
