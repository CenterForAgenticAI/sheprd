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

/// One chat open on the phone and the computer it runs on: what the chat
/// screen offers, and when it opens the chat there on its own. Walking away
/// re-arms both, so the next time the person sits down counts again.
public struct NearbyChat: Equatable, Sendable {
    public private(set) var near = false
    /// The person closed the capsule while near.
    public private(set) var dismissed = false
    /// The chat was shown on the computer while near.
    public private(set) var shown = false

    public init() {}

    /// The phone's nearness to the chat's computer, as the chat opens and
    /// whenever it changes. Answers whether to open the chat there now, on
    /// the phone's own.
    public mutating func update(near: Bool, setting: OpenNearby) -> Bool {
        if !near {
            self = NearbyChat()
            return false
        }
        self.near = true
        return setting == .automatic && !shown
    }

    /// The bar's button, while near.
    public func showsButton(_ setting: OpenNearby) -> Bool {
        near && setting != .off
    }

    /// The capsule over the composer, until it is used or closed.
    public func showsCapsule(_ setting: OpenNearby) -> Bool {
        near && setting == .offer && !dismissed && !shown
    }

    /// The chat is in front on the computer now.
    public mutating func didShow() {
        shown = true
    }

    /// The person closed the capsule.
    public mutating func dismiss() {
        dismissed = true
    }
}
