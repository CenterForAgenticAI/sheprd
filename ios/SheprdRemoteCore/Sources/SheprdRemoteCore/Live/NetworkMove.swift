import Foundation

/// Tells a move to another network (Wi-Fi to cellular, or back after none)
/// from the many path updates that change nothing for an open connection.
/// A connection stays on the network it was opened on: after a move it can
/// look open while nothing gets through, so it must be opened again.
public struct NetworkMove: Sendable {
    private var started = false
    private var interface: String?

    public init() {}

    /// Records the interface traffic now leaves by, `nil` for no network;
    /// whether connections opened before are on another one. Losing the
    /// network is not a move, but its return is, even on the same
    /// interface. The first update is where the phone already was.
    public mutating func moved(to interface: String?) -> Bool {
        defer {
            started = true
            self.interface = interface
        }
        return started && interface != nil && interface != self.interface
    }
}
