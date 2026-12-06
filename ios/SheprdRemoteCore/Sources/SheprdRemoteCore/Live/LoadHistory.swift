import Foundation

/// A computer's busy CPU and memory peaks over a range, as
/// `GET /api/v2/load/history` answers them
/// (`crates/sheprd-remote-control/src/load/history.rs`). Each step holds the
/// busiest half hour in it, its 95th percentile share, or nil where the
/// computer kept no samples; older computers answer 404.
public struct LoadHistory: Decodable, Hashable, Sendable {
    /// How far back a chart reaches; the computer sizes the steps so a
    /// range holds 48 at most.
    public enum Range: String, CaseIterable, Identifiable, Sendable {
        case day = "24h"
        case week = "7d"
        case month = "30d"
        case quarter = "90d"

        public var id: String { rawValue }
    }

    public var stepMinutes: Int
    /// When the last step ends.
    public var endMs: Int64
    public var cpu: [Int?]
    public var memory: [Int?]

    enum CodingKeys: String, CodingKey {
        case cpu, memory
        case stepMinutes = "step_minutes"
        case endMs = "end_ms"
    }

    public init(stepMinutes: Int, endMs: Int64, cpu: [Int?], memory: [Int?]) {
        self.stepMinutes = stepMinutes
        self.endMs = endMs
        self.cpu = cpu
        self.memory = memory
    }

    /// When the first step starts.
    public var start: Date {
        Date(timeIntervalSince1970: TimeInterval(endMs) / 1000 - TimeInterval(stepMinutes * 60 * max(cpu.count, 1)))
    }

    /// The busiest step's share, nil when no step has one.
    public static func peak(_ values: [Int?]) -> Int? { values.compactMap(\.self).max() }

    /// What one bar covers, such as "A bar per 4 hours".
    public var stepText: String {
        let unit: String
        switch stepMinutes {
        case let minutes where minutes % 1440 == 0:
            unit = minutes == 1440 ? "day" : "\(minutes / 1440) days"
        case let minutes where minutes % 60 == 0:
            unit = minutes == 60 ? "hour" : "\(minutes / 60) hours"
        case let minutes:
            unit = "\(minutes) minutes"
        }
        return "A bar per \(unit)"
    }
}
