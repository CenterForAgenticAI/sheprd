import Foundation

/// The part of a file an HTTP 206 answer holds: `bytes 0-1/4096`.
public struct ByteRange: Equatable, Sendable {
    public let start: Int64
    /// The last byte it holds, as HTTP counts.
    public let last: Int64
    /// The whole file's size.
    public let total: Int64

    public init?(contentRange: String) {
        let words = contentRange.split(separator: " ")
        guard words.count == 2, words[0].lowercased() == "bytes" else { return nil }
        let halves = words[1].split(separator: "/", omittingEmptySubsequences: false)
        guard halves.count == 2, let total = Self.number(halves[1]) else { return nil }
        let ends = halves[0].split(separator: "-", omittingEmptySubsequences: false)
        guard ends.count == 2, let start = Self.number(ends[0]), let last = Self.number(ends[1]),
              start <= last, last < total else { return nil }
        self.start = start
        self.last = last
        self.total = total
    }

    /// The `Range` header asking for `bytes`, which must not be empty.
    public static func header(_ bytes: Range<Int64>) -> String {
        "bytes=\(bytes.lowerBound)-\(bytes.upperBound - 1)"
    }

    private static func number(_ text: Substring) -> Int64? {
        guard !text.isEmpty, text.utf8.allSatisfy({ (48...57).contains($0) }) else { return nil }
        return Int64(text)
    }
}

/// How a video's length and position read: `7:55`, or `1:02:09`.
public enum VideoTime {
    public static func text(_ seconds: Double) -> String {
        let whole = seconds.isFinite ? Int(max(seconds, 0)) : 0
        let (hours, minutes, rest) = (whole / 3600, whole / 60 % 60, whole % 60)
        let tail = rest < 10 ? "0\(rest)" : "\(rest)"
        guard hours > 0 else { return "\(minutes):\(tail)" }
        return "\(hours):\(minutes < 10 ? "0" : "")\(minutes):\(tail)"
    }
}
