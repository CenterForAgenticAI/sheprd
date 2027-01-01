import Foundation

/// When Sheprd stops the chat's agent, or that it did:
/// `sheprd_chat_protocol::time_limit::TimeLimit`. The chat's computer
/// enforces it; this app only counts down to it.
public struct TimeLimit: Codable, Hashable, Sendable {
    /// By the computer's clock, in milliseconds since 1970.
    public var endsMs: UInt64
    /// The time is up. The agent stays stopped until the person writes.
    public var reached: Bool

    /// The lengths a phone offers, in seconds.
    public static let choices = [15 * 60, 30 * 60, 3600, 2 * 3600, 4 * 3600, 8 * 3600]
    /// The one picked before the person picks another.
    public static let usual = 3600
    /// What the line's menu adds at a tap.
    public static let step = 15 * 60
    /// The longest one the computer takes: a week.
    public static let longest = 7 * 24 * 3600
    /// From here on the countdown is drawn as urgent.
    public static let urgent = 60

    public init(endsMs: UInt64, reached: Bool = false) {
        self.endsMs = endsMs
        self.reached = reached
    }

    enum CodingKeys: String, CodingKey {
        case endsMs = "ends_ms"
        case reached
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        endsMs = try c.decode(UInt64.self, forKey: .endsMs)
        reached = try c.decodeIfPresent(Bool.self, forKey: .reached) ?? false
    }

    public var ends: Date { Date(timeIntervalSince1970: Double(endsMs) / 1000) }

    /// Whole seconds left, counting a started second as one.
    public func left(at now: Date) -> Int {
        max(0, Int(ends.timeIntervalSince(now).rounded(.up)))
    }

    /// This limit as it is once the computer moved its end `step` seconds later.
    public func extended(by step: Int = Self.step) -> TimeLimit {
        TimeLimit(endsMs: endsMs + UInt64(step) * 1000, reached: reached)
    }

    /// `seconds` as a clock counts them down: `59:07`, or `1:00:00`.
    public static func clock(_ seconds: Int) -> String {
        let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60)
        func two(_ value: Int) -> String { value < 10 ? "0\(value)" : "\(value)" }
        return hours > 0 ? "\(hours):\(two(minutes)):\(two(rest))" : "\(minutes):\(two(rest))"
    }

    /// A length as a choice names it: `15 min`, `1 hour`, `2 hours`.
    public static func name(_ seconds: Int) -> String {
        let hours = seconds / 3600
        return hours == 0 ? "\(seconds / 60) min" : hours == 1 ? "1 hour" : "\(hours) hours"
    }
}

extension Transcript {
    /// Whether the person can set a time limit from here: the chat's program
    /// lists the command only when it keeps limits.
    public var offersTimeLimit: Bool {
        !readOnly && commands.contains { $0.name == "timer" }
    }
}
