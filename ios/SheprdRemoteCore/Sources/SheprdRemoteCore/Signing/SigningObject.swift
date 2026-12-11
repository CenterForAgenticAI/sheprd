import Foundation

/// The commit or tag a computer asks to have signed, read from the very
/// bytes that are signed (`docs/remote-signing-plan.md`). Strict, as the
/// daemon's reader is (`control/signing/object.rs`): anything else gets no
/// signature under a commit's name.
public struct SigningObject: Hashable, Sendable {
    public enum Kind: Hashable, Sendable {
        case commit(tree: String, parents: [String])
        case tag(name: String, target: String, type: String)
    }

    public struct Person: Hashable, Sendable {
        public var name: String
        public var email: String
    }

    /// The largest object signed.
    public static let limit = 1024 * 1024

    public let bytes: Data
    public let kind: Kind
    public let author: Person
    /// Whose signature it is: GitHub compares this email with the key's owner.
    public let committer: Person
    public let subject: String
    public let body: String

    public init?(_ bytes: Data) {
        guard bytes.count <= Self.limit, let text = String(validating: bytes, as: UTF8.self),
              !text.utf8.contains(0) else { return nil }
        // Split as bytes: Swift reads "\r\n" as one character.
        guard let gap = Self.gap(bytes) else { return nil }
        var lines = Self.lines(bytes[..<gap])[...]
        func take(_ name: String) -> String? {
            guard let line = lines.first, line.hasPrefix(name + " ") else { return nil }
            lines.removeFirst()
            return String(line.dropFirst(name.count + 1))
        }
        if let tree = take("tree") {
            guard Self.isID(tree) else { return nil }
            var parents: [String] = []
            while let parent = take("parent") {
                guard Self.isID(parent) else { return nil }
                parents.append(parent)
            }
            guard let author = take("author").flatMap(Self.person),
                  let committer = take("committer").flatMap(Self.person) else { return nil }
            // Git may add others, each continued on lines that start with a space.
            for (index, line) in lines.enumerated() {
                if index > 0, line.hasPrefix(" ") { continue }
                guard let space = line.firstIndex(of: " "), space != line.startIndex,
                      !["tree ", "parent ", "author ", "committer ", "gpgsig"].contains(where: line.hasPrefix)
                else { return nil }
            }
            kind = .commit(tree: tree, parents: parents)
            self.author = author
            self.committer = committer
        } else {
            guard let object = take("object"), Self.isID(object), let type = take("type"), let name = take("tag"),
                  let tagger = take("tagger").flatMap(Self.person), lines.isEmpty else { return nil }
            kind = .tag(name: name, target: object, type: type)
            author = tagger
            committer = tagger
        }
        self.bytes = bytes
        let message = String(decoding: bytes[(gap + 2)...], as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = message.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
        subject = Self.visible(parts.first.map(String.init) ?? "")
        body = Self.visible(parts.count > 1 ? parts[1].trimmingCharacters(in: .whitespacesAndNewlines) : "", lines: true)
    }

    private static func gap(_ bytes: Data) -> Data.Index? {
        bytes.range(of: Data("\n\n".utf8))?.lowerBound
    }

    private static func lines(_ head: Data) -> [String] {
        head.split(separator: UInt8(ascii: "\n"), omittingEmptySubsequences: false).map { String(decoding: $0, as: UTF8.self) }
    }

    /// A SHA-1 or SHA-256 object id.
    static func isID(_ text: String) -> Bool {
        [40, 64].contains(text.utf8.count) && text.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    /// `Name <email> SECONDS ZONE`, with the only angle brackets there: Git
    /// writes no others, and a second email would be read differently by
    /// whoever else reads the commit. Read as bytes, as the daemon does.
    private static func person(_ text: String) -> Person? {
        let bytes = Array(text.utf8)
        let (less, more) = (UInt8(ascii: "<"), UInt8(ascii: ">"))
        guard bytes.count(where: { $0 == less }) == 1, bytes.count(where: { $0 == more }) == 1,
              let open = bytes.firstIndex(of: less), let close = bytes.firstIndex(of: more), open < close,
              bytes[(close + 1)...].first == UInt8(ascii: " ") else { return nil }
        let when = bytes[(close + 2)...].split(separator: UInt8(ascii: " "), omittingEmptySubsequences: false)
        func digits(_ text: ArraySlice<UInt8>) -> Bool { text.allSatisfy { (48...57).contains($0) } }
        guard when.count == 2, (1...18).contains(when[0].count), digits(when[0]), when[1].count == 5,
              [UInt8(ascii: "+"), UInt8(ascii: "-")].contains(when[1][when[1].startIndex]), digits(when[1].dropFirst())
        else { return nil }
        return Person(
            name: visible(String(decoding: bytes[..<open], as: UTF8.self).trimmingCharacters(in: .whitespaces)),
            email: visible(String(decoding: bytes[(open + 1)..<close], as: UTF8.self))
        )
    }

    /// Text as it is, with what would hide or reorder it on screen shown as
    /// its code: control characters, direction changes, invisible marks.
    public static func visible(_ text: String, lines: Bool = false) -> String {
        var shown = String.UnicodeScalarView()
        for scalar in text.unicodeScalars {
            if lines, scalar == "\n" || scalar == "\t" {
                shown.append(scalar)
                continue
            }
            switch scalar.properties.generalCategory {
            // A joiner holds an emoji together and hides nothing.
            case .format where scalar.value == 0x200D: shown.append(scalar)
            case .control, .format, .lineSeparator, .paragraphSeparator, .privateUse:
                shown.append(contentsOf: "\\u{\(String(scalar.value, radix: 16))}".unicodeScalars)
            default: shown.append(scalar)
            }
        }
        return String(shown)
    }
}
