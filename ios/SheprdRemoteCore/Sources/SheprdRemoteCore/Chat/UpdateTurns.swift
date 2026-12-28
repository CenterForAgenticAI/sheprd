import Foundation

/// An update Sheprd sent on one line, with how it reads at a glance, as
/// `sheprd_chat_protocol::Digest` sums it up: for a chat's row and the line
/// between two turns.
public struct UpdateDigest: Codable, Hashable, Sendable {
    public enum Kind: String, Codable, Hashable, Sendable {
        case pullRequests = "pull_requests"
        case workers, cpu, memory, disk, move
        /// A kind from a newer computer.
        case other

        public init(from decoder: Decoder) throws {
            self = (try? decoder.singleValueContainer().decode(String.self)).flatMap(Self.init(rawValue:)) ?? .other
        }
    }

    public enum Mark: String, Codable, Hashable, Sendable {
        case passed, failed, note

        public init(from decoder: Decoder) throws {
            self = (try? decoder.singleValueContainer().decode(String.self)).flatMap(Self.init(rawValue:)) ?? .note
        }
    }

    /// Checks that passed while others still run: no news to act on.
    public struct Passing: Codable, Hashable, Sendable {
        /// The pull requests, as `#7`.
        public var subject: String
        public var count: Int
        /// The same with their repositories; nil from an older computer.
        public var about: String?

        /// Only updates about the same pull requests gather.
        var key: String { about ?? subject }

        public init(subject: String, count: Int, about: String? = nil) {
            self.subject = subject
            self.about = about
            self.count = count
        }
    }

    public var kind: Kind
    public var mark: Mark
    public var text: String
    public var passing: Passing?

    public init(kind: Kind, mark: Mark, text: String, passing: Passing? = nil) {
        self.kind = kind
        self.mark = mark
        self.text = text
        self.passing = passing
    }

    /// The symbol that starts its line.
    public var symbol: String {
        switch (mark, kind) {
        case (.passed, _): "checkmark"
        case (.failed, _): "xmark"
        case (.note, .pullRequests): "arrow.triangle.pull"
        case (.note, .workers): "arrow.triangle.branch"
        case (.note, .cpu): "cpu"
        case (.note, .memory): "memorychip"
        case (.note, .disk): "internaldrive"
        case (.note, .move): "arrow.left.arrow.right"
        case (.note, .other): "bell"
        }
    }
}

/// The line a turn an update woke starts with, in place of the divider and
/// a prompt the person never wrote.
public struct UpdateLine: Hashable, Sendable {
    public var digest: UpdateDigest
    /// Earlier turns that said only that more checks passed, drawn under
    /// this one line or, once `isOpen`, above it.
    public var earlier = 0
    public var isOpen = false
    /// The prompts of every turn it gathers, its own too: what hiding them
    /// again closes.
    public var run: Set<EntryId> = []
    /// When the first and the last of its turns ended.
    public var from: Date?
    public var to: Date?

    public init(digest: UpdateDigest, earlier: Int = 0, isOpen: Bool = false, from: Date? = nil, to: Date? = nil) {
        self.digest = digest
        self.earlier = earlier
        self.isOpen = isOpen
        self.from = from
        self.to = to
    }

    /// `5:52 PM`, or `5:41 – 5:52 PM` for several.
    public func time(locale: Locale = .autoupdatingCurrent, timeZone: TimeZone = .autoupdatingCurrent) -> String? {
        guard let to else { return nil }
        var style = Date.FormatStyle(date: .omitted, time: .shortened, locale: locale)
        style.timeZone = timeZone
        guard let from, from < to, !isOpen else { return to.formatted(style) }
        var span = Date.IntervalFormatStyle(date: .omitted, time: .shortened, locale: locale)
        span.timeZone = timeZone
        return (from ..< to).formatted(span)
    }
}

/// A chat's turns with those updates woke told apart, and runs of them that
/// say only that more checks passed folded into the last.
public struct UpdateTurns {
    public var turns: [ArraySlice<Entry>] = []
    /// The line each update's turn starts with, by its prompt.
    public var lines: [EntryId: UpdateLine] = [:]
    /// Turns whose line says all their footer would.
    public var plain: Set<EntryId> = []
    /// Ends drawn as no row of their own, to the last reply before them or
    /// else the prompt whose line stands for them.
    public var ends: [EntryId: EntryId] = [:]
    /// Each entry folded away, to the prompt whose line opens it.
    public var folded: [EntryId: EntryId] = [:]

    /// `opened` are the prompts of runs shown in full, by their last turn's
    /// prompt when opened; a run that grew since stays open.
    public init(_ turns: [ArraySlice<Entry>], opened: Set<EntryId> = [], folds: Bool = true, digest: (Entry) -> UpdateDigest?) {
        var run: [ArraySlice<Entry>] = []
        var passing: UpdateDigest.Passing?
        // Whether the turn before ended, so the next prompt starts one of
        // its own rather than joining it.
        var ended = true

        func close() {
            guard let last = run.last, let id = last.first?.id, var line = lines[id], let subject = passing?.subject else {
                run = []
                passing = nil
                return
            }
            if run.count > 1 {
                let isOpen = run.contains { opened.contains($0.first?.id ?? id) }
                line.earlier = run.count - 1
                line.isOpen = isOpen
                line.run = Set(run.compactMap(\.first?.id))
                line.from = run.lazy.compactMap { Self.end($0) }.first
                if !isOpen {
                    let count = run.compactMap { $0.first.flatMap { lines[$0.id]?.digest.passing?.count } }.reduce(0, +)
                    line.digest.text = "\(subject) · \(count) checks passed"
                    for turn in run.dropLast() {
                        for entry in turn { folded[entry.id] = id }
                        if let hidden = turn.first?.id { lines[hidden] = nil }
                    }
                    run = [last]
                }
                lines[id] = line
            }
            self.turns += run
            run = []
            passing = nil
        }

        for turn in turns {
            let startsTurn = ended
            ended = turn.contains { if case .turn = $0.kind { true } else { false } }
            guard let prompt = turn.first, case .user = prompt.kind, prompt.guest == nil, let digest = digest(prompt) else {
                close()
                self.turns.append(turn)
                continue
            }
            let end = Self.end(turn)
            lines[prompt.id] = UpdateLine(digest: digest, to: end)
            let isPlain = startsTurn && Self.isPlain(turn)
            if isPlain {
                plain.insert(prompt.id)
                var said = prompt.id
                for entry in turn {
                    switch entry.kind {
                    case let .agent(text) where !text.allSatisfy(\.isWhitespace): said = entry.id
                    case .turn: ends[entry.id] = said
                    default: break
                    }
                }
            }
            guard folds, isPlain, let checks = digest.passing else {
                close()
                self.turns.append(turn)
                continue
            }
            if passing?.key != checks.key { close() }
            passing = checks
            run.append(turn)
        }
        close()
    }

    private static func end(_ turn: ArraySlice<Entry>) -> Date? {
        turn.lazy.compactMap { entry -> Date? in
            guard case let .turn(summary) = entry.kind, let ms = summary.endedMs else { return nil }
            return Date(timeIntervalSince1970: Double(ms) / 1000)
        }.last
    }

    /// Whether a turn did nothing its line cannot stand for: it did not
    /// fail, change a file, warn, show a picture, or ask the person anything.
    static func isPlain(_ turn: ArraySlice<Entry>) -> Bool {
        turn.dropFirst().allSatisfy { entry in
            switch entry.kind {
            case .user, .thought: true
            case .notice, .image: false
            case let .agent(text): !drawsMore(text)
            case let .turn(summary): summary.end == .done && summary.patch == nil
            case let .tool(tool):
                ![.edit, .delete, .move].contains(tool.kind) && !tool.content.contains {
                    switch $0 {
                    case .diff, .image: true
                    default: false
                    }
                }
            }
        }
    }

    /// Whether `text` draws more than words: a fenced block, which may be a
    /// page or a component, a picture, a link alone on its line, which may
    /// be a video, a card, buttons, or an effect.
    /// `::next` suggestions alone draw nothing in the chat.
    private static func drawsMore(_ text: String) -> Bool {
        if ["```", "~~~", "!["].contains(where: text.contains) { return true }
        return text.split(whereSeparator: \.isNewline).contains { line in
            let line = line.trimmingCharacters(in: .whitespaces)
            return line.hasPrefix("::") && !line.hasPrefix("::next ") || line.hasPrefix("[") && line.hasSuffix(")")
        }
    }
}
