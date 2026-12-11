import Foundation

/// What a search typed over the lists matches: names that contain it,
/// whatever their case, and, for a number such as `2206` or `#2206`, the
/// pull request of that number.
public struct ListSearch: Sendable {
    private let needle: String
    /// The digits of a pull request's number, without its `#`.
    private let number: String?

    public init(_ query: String) {
        needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let digits = needle.hasPrefix("#") ? needle.dropFirst() : needle[...]
        number = !digits.isEmpty && digits.utf8.allSatisfy { (0x30...0x39).contains($0) } ? String(digits) : nil
    }

    /// Whether one of `names` holds the query, or `pullRequest` has its
    /// number so far. A blank query matches everything.
    public func matches(_ names: [String?], pullRequest: @autoclosure () -> UInt64?) -> Bool {
        guard !needle.isEmpty else { return true }
        for name in names.lazy.compactMap({ $0?.lowercased() }) {
            if name.contains(needle) { return true }
            // A branch or title rarely writes the `#`.
            if let number, name.contains(number) { return true }
        }
        guard let number, let pull = pullRequest() else { return false }
        return String(pull).hasPrefix(number)
    }
}
