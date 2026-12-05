import Foundation

/// The `home_changes` message: what changed of the last home the socket
/// sent (`docs/ios-app-plan.md`, "The v2 wire, exactly"). `home` holds
/// every field but only the workspaces that changed; `order` names every
/// workspace in order, so one missing from `home` is the one held.
public struct HomeChanges: Decodable, Hashable, Sendable {
    public var home: Home
    public var order: [String]

    /// The whole home this makes of `held`; nil without one, or when it
    /// names a workspace neither carries.
    public func applied(to held: Home?) -> Home? {
        guard let held else { return nil }
        let changed = Dictionary(home.workspaces.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let kept = Dictionary(held.workspaces.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var whole = home
        whole.workspaces = []
        for id in order {
            guard let workspace = changed[id] ?? kept[id] else { return nil }
            whole.workspaces.append(workspace)
        }
        return whole
    }
}

/// A live socket's home, held so its `home_changes` read as whole homes:
/// the rest of the app only ever sees `home`. One per socket, as the
/// computer starts each socket's home with a whole one.
public struct LiveHome {
    private var held: Home?

    public init() {}

    /// The event `data` carries, a `home_changes` read as the home it
    /// makes. Throws `LiveHomeLost` when a change cannot be applied: the
    /// socket must close, since later changes would build on a wrong home,
    /// and its next connection starts with a whole one. Any other message
    /// it cannot read throws its decoding error, and may be skipped.
    public mutating func event(from data: Data) throws -> LiveEvent {
        let decoder = JSONDecoder()
        let type = (try? decoder.decode(Kind.self, from: data))?.type
        if type == "home_changes" {
            guard let changes = try? decoder.decode(HomeChanges.self, from: data) else {
                held = nil
                throw LiveHomeLost.unreadable
            }
            guard let home = changes.applied(to: held) else {
                held = nil
                throw LiveHomeLost.unknownWorkspace
            }
            held = home
            return .home(home)
        }
        do {
            let event = try decoder.decode(LiveEvent.self, from: data)
            if case let .home(home) = event { held = home }
            return event
        } catch {
            // Later changes would have nothing to build on.
            if type == "home" { held = nil }
            throw error
        }
    }

    private struct Kind: Decodable {
        let type: String
    }
}

/// Why a `home_changes` could not be read as a whole home.
public enum LiveHomeLost: Error, Equatable {
    /// It did not decode.
    case unreadable
    /// It names a workspace neither it nor the held home carries, or no
    /// home was held.
    case unknownWorkspace
}
