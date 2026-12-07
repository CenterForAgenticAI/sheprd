import Foundation

/// Favorite toggles sent from this phone before the computer's next `home`
/// reflects them, so tapping the star responds at once and stays put across
/// in-flight snapshots and quick reversals until the computer confirms or
/// refuses the latest choice.
///
/// Writes for the same key are serialized through a single per-key loop:
/// rapid taps update the latest desired state and coalesce rather than
/// racing concurrent HTTP requests.
public struct PendingFavorites<Key: Hashable & Sendable>: Equatable, Sendable {
    public struct Request: Equatable, Sendable {
        public var favorite: Bool
        public var token: UInt64
    }

    private struct Entry: Equatable, Sendable {
        var favorite: Bool
        var token: UInt64
        var sending: Bool
        var confirmed: Bool
        var coalesced: Bool
    }

    private var entries: [Key: Entry] = [:]
    private var nextToken: UInt64 = 1

    public init() {}

    /// Records a toggle of `key` to `favorite`. Returns its token and
    /// whether the caller should start the per-key write loop (false when
    /// one is already running and will pick up the newer choice next).
    public mutating func begin(_ key: Key, favorite: Bool) -> (token: UInt64, shouldStart: Bool) {
        let alreadySending = entries[key]?.sending == true
        let token = nextToken
        nextToken &+= 1
        entries[key] = Entry(
            favorite: favorite,
            token: token,
            sending: true,
            confirmed: false,
            coalesced: entries[key]?.coalesced ?? false
        )
        return (token, !alreadySending)
    }

    /// The next unconfirmed request the per-key write loop should send.
    public func nextToSend(for key: Key) -> Request? {
        guard let entry = entries[key], entry.sending, !entry.confirmed else { return nil }
        return Request(favorite: entry.favorite, token: entry.token)
    }

    /// Marks `token` accepted by the computer. Returns `true` when a newer
    /// tap superseded `token` so the write loop should immediately send the
    /// latest desired state; returns `false` when the loop may stop.
    public mutating func complete(_ key: Key, token: UInt64, matchesServer: Bool) -> Bool {
        guard var entry = entries[key] else { return false }
        if entry.token != token {
            entry.coalesced = true
            entries[key] = entry
            return true
        }
        if matchesServer && !entry.coalesced {
            entries[key] = nil
            return false
        }
        entry.sending = false
        entry.confirmed = true
        entries[key] = entry
        return false
    }

    /// Records that `token` failed. Returns `true` when a newer tap already
    /// superseded `token` (the loop continues with the newer tap and ignores
    /// this stale failure); returns `false` and reverts the optimistic state
    /// when `token` is still the latest tap.
    public mutating func fail(_ key: Key, token: UInt64) -> Bool {
        guard let entry = entries[key] else { return false }
        if entry.token != token { return true }
        entries[key] = nil
        return false
    }

    /// Drops pending toggles for keys matching `scope` once the latest write
    /// has been confirmed with no request in flight and the computer's `home`
    /// shows that state, or once `home` no longer lists the pane.
    public mutating func settle(where scope: (Key) -> Bool, serverState: (Key) -> Bool?) {
        for (key, entry) in entries where scope(key) {
            let current = serverState(key)
            if current == nil {
                entries[key] = nil
            } else if entry.confirmed, !entry.sending, current == entry.favorite {
                entries[key] = nil
            }
        }
    }

    /// The favorite state to show for `key`: the pending toggle if any,
    /// otherwise what the computer last sent.
    public func favorite(for key: Key, server: Bool) -> Bool {
        entries[key]?.favorite ?? server
    }

    /// Drops every key `gone` matches, as forgetting a computer does.
    public mutating func forget(where gone: (Key) -> Bool) {
        entries = entries.filter { !gone($0.key) }
    }
}
