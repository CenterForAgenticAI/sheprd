import Foundation

/// A vault value in memory: the one place the plain text lives between
/// opening and use. Its descriptions are redacted, so neither a log line,
/// `print`, nor a debugger summary shows it; read `text` only where the
/// value is used.
public struct VaultSecret: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public let text: String

    public init(_ text: String) { self.text = text }

    public var description: String { "VaultSecret(redacted)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: []) }
}

/// Why the vault refused a change or could not open a value.
public enum VaultError: Error, Equatable, Sendable {
    case nameInvalid
    case nameTaken
    case valueBlank
    case valueTooLarge
    case labelTooLong
    case noteTooLong
    case full
    case notFound
    /// A sealed value does not open: wrong key, tampered, or another
    /// record's id or name.
    case open
    /// A vault file of a version or shape this build does not read.
    case format
}

extension VaultError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .nameInvalid:
            "Use letters, digits, and underscores, not starting with a digit, at most \(VaultRules.nameMaxBytes) characters."
        case .nameTaken: "Another secret already has this name."
        case .valueBlank: "Enter a value."
        case .valueTooLarge: "The value is larger than 64 KiB."
        case .labelTooLong: "The label is longer than \(VaultRules.labelMaxCharacters) characters."
        case .noteTooLong: "The note is longer than 4 KiB."
        case .full: "The vault holds at most \(VaultRules.maxEntries) secrets."
        case .notFound: "This secret is no longer in the vault."
        case .open: "This value cannot be opened."
        case .format: "The vault file cannot be read."
        }
    }
}

/// The vault's limits, shared with Android and the Rust writer
/// (`docs/mobile-secret-vault-plan.md`, Data model).
public enum VaultRules {
    public static let nameMaxBytes = 128
    /// `sheprd_credentials::LIMIT`.
    public static let valueMaxBytes = 65_536
    public static let maxEntries = 1_000
    /// Counted in Unicode scalars (code points), as Android counts them.
    public static let labelMaxCharacters = 200
    /// UTF-8 bytes.
    public static let noteMaxBytes = 4_096

    /// `^[A-Za-z_][A-Za-z0-9_]*$`, 1 to 128 bytes: the environment key
    /// `validate_key` accepts.
    public static func isValidName(_ name: String) -> Bool {
        let bytes = Array(name.utf8)
        guard let first = bytes.first, bytes.count <= nameMaxBytes else { return false }
        func letter(_ byte: UInt8) -> Bool { (0x41...0x5A).contains(byte) || (0x61...0x7A).contains(byte) || byte == 0x5F }
        return letter(first) && bytes.dropFirst().allSatisfy { letter($0) || (0x30...0x39).contains($0) }
    }

    public static func checkName(_ name: String) throws(VaultError) {
        guard isValidName(name) else { throw .nameInvalid }
    }

    /// Text that is not only whitespace, at most 64 KiB of UTF-8.
    public static func checkValue(_ value: VaultSecret) throws(VaultError) {
        guard !value.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw .valueBlank }
        guard value.text.utf8.count <= valueMaxBytes else { throw .valueTooLarge }
    }

    public static func checkLabel(_ label: String) throws(VaultError) {
        guard label.unicodeScalars.count <= labelMaxCharacters else { throw .labelTooLong }
    }

    public static func checkNote(_ note: String) throws(VaultError) {
        guard note.utf8.count <= noteMaxBytes else { throw .noteTooLong }
    }
}
