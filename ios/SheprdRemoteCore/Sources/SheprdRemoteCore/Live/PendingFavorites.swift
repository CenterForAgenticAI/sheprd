import Foundation

/// Favorite toggles sent from this phone before the computer's next `home`
/// reflects them, so tapping the star responds at once and stays put across
/// in-flight snapshots until the computer confirms or refuses the change.
public struct PendingFavorites<Key: Hashable & Sendable>: Equatable, Sendable {
    private struct Entry: Equatable, Sendable {
        var favorite: Bool
        var token: UInt64
        var confirmed = false
    }

    private var entries: [Key: Entry] = [:]
    private var nextToken: UInt64 = 1

    public init() {}

    /// Records a toggle of `key` to `favorite` and returns its token so an
    /// earlier request cannot overwrite a newer tap.
    public mutating func begin(_ key: Key, favorite: Bool) -> UInt64 {
        let token = nextToken
        nextToken &+= 1
        entries[key] = Entry(favorite: favorite, token: token)
        return token
    }

    /// Reverts the toggle for `token` when the computer refused or could
    /// not be reached; leaves a newer tap alone.
    public mutating func fail(_ key: Key, token: UInt64) {
        guard entries[key]?.token == token else { return }
        entries[key] = nil
    }

    /// Marks the toggle for `token` accepted by the computer. Drops it at
    /// once when `matchesServer` is already true; otherwise keeps it until
    /// a `home` carries the new state.
    public mutating func confirm(_ key: Key, token: UInt64, matchesServer: Bool) {
        guard entries[key]?.token == token else { return }
        if matchesServer {
            entries[key] = nil
        } else {
            entries[key]?.confirmed = true
        }
    }

    /// Drops pending toggles for keys matching `scope` once the computer's
    /// latest `home` shows the requested state or no longer lists the pane.
    public mutating func settle(where scope: (Key) -> Bool, serverState: (Key) -> Bool?) {
        for (key, entry) in entries where scope(key) {
            let current = serverState(key)
            if current == nil || current == entry.favorite {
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
