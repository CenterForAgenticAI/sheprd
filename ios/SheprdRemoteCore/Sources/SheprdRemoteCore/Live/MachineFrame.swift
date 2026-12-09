import Foundation

/// Response of `GET /api/v2/machines/{name}/frame`.
public enum MachineFrameResult: Equatable, Sendable {
    /// A newly changed scaled JPEG frame (`200 OK`).
    case image(data: Data, hash: String, screenWidth: Int, screenHeight: Int)
    /// The screen still matches the requested `since` hash (`304 Not Modified`, 0 body bytes).
    case unchanged(hash: String, screenWidth: Int, screenHeight: Int)

    public var hash: String {
        switch self {
        case let .image(_, hash, _, _), let .unchanged(hash, _, _): hash
        }
    }

    public var changed: Bool {
        if case .image = self { true } else { false }
    }
}

/// Bandwidth and refresh cadence mode for live VM viewing on mobile.
public enum MachineStreamMode: String, CaseIterable, Sendable {
    /// Fast adaptive updates (~0.5s active, backs off to 3s when idle).
    case live
    /// Ultra-low-bandwidth periodic updates (2.5s active, 5s idle, 480px q=45).
    case slow
    /// Zero background polling: captures 1 crisp frame on open and after each agent action.
    case onAction
    /// Stopped: zero network requests.
    case paused

    public var label: String {
        switch self {
        case .live: "Live"
        case .slow: "Eco"
        case .onAction: "On action"
        case .paused: "Paused"
        }
    }

    /// Whether this mode polls on a timer versus waiting for agent actions.
    public var pollsPeriodically: Bool {
        switch self {
        case .live, .slow: true
        case .onAction, .paused: false
        }
    }
}

/// Adaptive pacing and width controller that keeps mobile VM viewing fast on
/// good links and gentle on cellular / relayed links.
public struct MachineFramePacer: Equatable, Sendable {
    public static let liveFastMs: UInt64 = 500
    public static let liveMaxIdleMs: UInt64 = 3_000
    public static let slowFastMs: UInt64 = 2_500
    public static let slowMaxIdleMs: UInt64 = 5_000

    public var mode: MachineStreamMode = .live
    public var resumeMode: MachineStreamMode = .live
    public var unchangedStreak: Int = 0
    public var width: Int = 640

    public init(mode: MachineStreamMode = .live, width: Int = 640) {
        self.mode = mode
        self.resumeMode = mode == .paused ? .live : mode
        self.width = width
    }

    public mutating func setMode(_ next: MachineStreamMode) {
        if next != .paused {
            resumeMode = next
        }
        mode = next
        unchangedStreak = 0
    }

    public mutating func toggleSpeed() {
        switch mode {
        case .live: setMode(.slow)
        case .slow: setMode(.onAction)
        case .onAction, .paused: setMode(.live)
        }
    }

    public mutating func togglePause() {
        if mode == .paused {
            setMode(resumeMode)
        } else {
            setMode(.paused)
        }
    }

    /// Target `(width, quality)` for the next HTTP request.
    public func requestParams(expanded: Bool) -> (width: Int, quality: Int) {
        switch mode {
        case .slow:
            (min(max(width, 256), 480), 45)
        case .onAction:
            if expanded {
                (min(max(width, 320), 1088), 70)
            } else {
                (min(max(width, 320), 640), 65)
            }
        case .live, .paused:
            if expanded {
                (min(max(width, 320), 1088), 65)
            } else {
                (min(max(width, 256), 640), 55)
            }
        }
    }

    /// Records a completed fetch and returns the delay (in milliseconds) before
    /// the next fetch.
    public mutating func record(changed: Bool, rttMs: UInt64, expanded: Bool) -> UInt64 {
        let cap = mode == .slow ? 480 : (expanded ? 1088 : 640)
        if rttMs > 600 {
            width = max(256, (width * 3) / 4)
        } else if rttMs < 200 {
            width = min(cap, width + 64)
        }
        if changed {
            unchangedStreak = 0
        } else {
            unchangedStreak = min(unchangedStreak + 1, 8)
        }
        return nextDelayMs()
    }

    public func nextDelayMs() -> UInt64 {
        switch mode {
        case .paused, .onAction:
            return 60_000
        case .live:
            let shift = UInt64(min(unchangedStreak, 4))
            return min(Self.liveFastMs << shift, Self.liveMaxIdleMs)
        case .slow:
            let shift = UInt64(min(unchangedStreak, 2))
            return min(Self.slowFastMs << shift, Self.slowMaxIdleMs)
        }
    }
}
