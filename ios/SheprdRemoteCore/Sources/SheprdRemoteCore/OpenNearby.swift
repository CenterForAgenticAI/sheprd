import Foundation

/// Whether a chat open on the phone also opens in Sheprd on the computer it
/// runs on, once the phone is near that computer (presence over Bluetooth).
public enum OpenNearby: String, CaseIterable, Identifiable, Sendable {
    /// Never offered.
    case off
    /// A capsule over the composer offers it; the bar's button too.
    case offer
    /// It opens there on its own, once per chat while near; the computer
    /// obeys only while someone uses it.
    case automatic

    /// Where the choice is kept.
    public static let key = "openNearby"
    public static let fallback = OpenNearby.offer

    public var id: Self { self }

    public var title: String {
        switch self {
        case .off: "Never"
        case .offer: "Offer"
        case .automatic: "Automatically"
        }
    }
}

/// What each chat did during the phone's current stay near each computer:
/// shown there, or its capsule closed. A stay is numbered (`visit`) as the
/// phone comes near, so a new one re-arms every chat, and leaving a chat's
/// screen and coming back within one does not. Kept per computer, for the
/// current stay only, so it stays as small as the chats opened there.
public struct NearbyVisits<Computer: Hashable & Sendable, Chat: Hashable & Sendable>: Sendable {
    private struct Stay: Sendable {
        var visit: Int
        var shown: Set<Chat> = []
        var dismissed: Set<Chat> = []
    }

    private var stays: [Computer: Stay] = [:]

    public init() {}

    /// The bar's button, while near (`visit` is the stay, `nil` away).
    public func showsButton(visit: Int?, setting: OpenNearby) -> Bool {
        visit != nil && setting != .off
    }

    /// The capsule over the composer, until it is used or closed.
    public func showsCapsule(_ chat: Chat, on computer: Computer, visit: Int?, setting: OpenNearby) -> Bool {
        guard let visit, setting == .offer else { return false }
        let stay = stay(computer, visit)
        return !stay.shown.contains(chat) && !stay.dismissed.contains(chat)
    }

    /// Whether to open the chat there now, on the phone's own: once per
    /// chat per stay.
    public func opensOnItsOwn(_ chat: Chat, on computer: Computer, visit: Int?, setting: OpenNearby) -> Bool {
        guard let visit, setting == .automatic else { return false }
        return !stay(computer, visit).shown.contains(chat)
    }

    /// The chat was shown there, or an automatic attempt was made.
    public mutating func didShow(_ chat: Chat, on computer: Computer, visit: Int) {
        var stay = stay(computer, visit)
        stay.shown.insert(chat)
        stays[computer] = stay
    }

    /// The person closed the capsule.
    public mutating func dismiss(_ chat: Chat, on computer: Computer, visit: Int) {
        var stay = stay(computer, visit)
        stay.dismissed.insert(chat)
        stays[computer] = stay
    }

    /// What `computer`'s stay `visit` holds; an older stay holds nothing.
    private func stay(_ computer: Computer, _ visit: Int) -> Stay {
        stays[computer].flatMap { $0.visit == visit ? $0 : nil } ?? Stay(visit: visit)
    }
}
