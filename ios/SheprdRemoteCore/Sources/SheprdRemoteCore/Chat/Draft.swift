import Foundation

/// Multi-device drafts: what the person typed in a chat's composer and has
/// not sent, shared by every client of the chat, so a message begun on one
/// device is finished on another: `sheprd_chat_protocol::Draft`. A program
/// that keeps drafts starts with an empty one from the nil editor; empty
/// text is no draft.
public struct Draft: Codable, Hashable, Sendable {
    public var text: String
    /// The composer that wrote it, chosen at random by each composer, so
    /// it knows its own edits when they come back.
    public var editor: UUID

    /// The longest draft a program takes, in UTF-8 bytes: its
    /// `MAX_PROMPT_SIZE`.
    public static let maxBytes = 256 * 1024

    /// The editor of a program's first, empty draft.
    public static let noEditor = UUID(uuid: (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))

    public init(text: String = "", editor: UUID = Draft.noEditor) {
        self.text = text
        self.editor = editor
    }

    /// Whether a program takes `text` as a draft.
    public static func fits(_ text: String) -> Bool { text.utf8.count <= maxBytes }
}

/// One composer's side of the shared draft (`DraftSync` in Rust, which the
/// desktop runs): which of the program's drafts it shows, and which of its
/// own edits the program has yet to hear.
///
/// The composer reports the program's draft with `observe` whenever the
/// transcript may have changed, and asks `edited` a moment after typing
/// stops. A draft another composer wrote replaces the text only while this
/// one has no edit of its own waiting to be sent; otherwise that edit, sent
/// next, wins.
public struct DraftSync: Sendable {
    public let editor: UUID
    /// The text the program holds as far as this composer knows: what it
    /// last sent or took; `nil` until it first saw the program's draft.
    public private(set) var synced: String?
    /// The program's draft as last observed.
    private var seen: Draft?

    public init(editor: UUID = UUID()) {
        self.editor = editor
    }

    /// Takes the program's draft, `nil` from a program that keeps none,
    /// while the composer holds `typed`; returns the text the composer
    /// should hold instead, when it should change.
    public mutating func observe(_ draft: Draft?, typed: String) -> String? {
        if seen == draft { return nil }
        seen = draft
        // This composer's own edit, perhaps older than what it holds now.
        guard let draft, draft.editor != editor else { return nil }
        // A program's first draft, empty: nothing to take, and whatever is
        // typed here is sent next, even into a program that just restarted.
        if draft.editor == Draft.noEditor {
            synced = draft.text
            return nil
        }
        // At first sight another composer's draft, even cleared, is newer
        // than one restored here; later, only while nothing waits to be sent.
        guard synced == nil || synced == typed else { return nil }
        synced = draft.text
        return draft.text == typed ? nil : draft.text
    }

    /// The command that tells the program the composer now holds `typed`,
    /// when it does not know yet; `nil` also while the program keeps no
    /// drafts or the text is too long to share.
    public mutating func edited(_ typed: String) -> ChatCommand? {
        guard seen != nil, synced != typed, synced != nil || !typed.isEmpty, Draft.fits(typed) else { return nil }
        synced = typed
        return .setDraft(text: typed, editor: editor)
    }
}
