import Foundation

/// An effect on the Markdown an agent wraps between `:::slam` and `:::`
/// (`chat/effects.rs` on the desktop; how a reply asks for one is
/// `ChatDirective`'s).
public enum BubbleEffect: String, CaseIterable, Codable, Hashable, Sendable {
    // keep-sorted start
    case gentle
    case ink
    case loud
    case slam
    // keep-sorted end

    /// The name its replay link shows.
    public var label: String {
        switch self {
        case .gentle: "Gentle"
        case .ink: "Invisible ink"
        case .loud: "Loud"
        case .slam: "Slam"
        }
    }

    /// How long it plays, in seconds.
    public var length: Double {
        switch self {
        case .gentle: 2.2
        case .ink: 4
        case .loud: 1.6
        case .slam: 0.9
        }
    }

    /// Longer than any bubble plays, after which its start is forgotten.
    public static let longest = allCases.map(\.length).max() ?? 0

    /// The effect a line such as `:::slam` opens (`ChatDirective`).
    public init?(opening line: String) {
        guard case let .bubble(effect, _, _) = ChatDirective(line: line) else { return nil }
        self = effect
    }
}

/// An effect over the chat screen, and nothing beyond it, that a line such
/// as `::confetti` asks for.
public enum ScreenEffect: String, CaseIterable, Codable, Hashable, Sendable {
    // keep-sorted start
    case balloons
    case celebration
    case confetti
    case echo
    case fireworks
    case lasers
    case love
    case spotlight
    /// A nudge, as MSN Messenger's: the chat shakes and buzzes to get the
    /// person's attention.
    case wizz
    case zap
    // keep-sorted end

    public var label: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }

    /// How long it plays, in seconds.
    public var length: Double {
        switch self {
        case .balloons: 4.2
        case .celebration: 3.4
        case .confetti: 3.4
        case .echo: 3.8
        case .fireworks: 4
        case .lasers: 3.6
        case .love: 3
        case .spotlight: 3.3
        case .wizz: 1.2
        case .zap: 4.6
        }
    }

    /// The effect a line such as `::confetti` asks for. `:::slam` is a
    /// bubble's opening, not a screen effect named `:slam`.
    public init?(line: String) {
        guard case let .screen(effect) = ChatDirective(line: line) else { return nil }
        self = effect
    }
}

/// A line trimmed, if it may hold a directive: indented by three spaces at
/// most, as a line indented further is code.
func directive(_ line: String) -> String? {
    let indent = line.prefix { $0 == " " || $0 == "\t" }
    guard indent.count <= 3, !indent.contains("\t") else { return nil }
    return line.trimmingCharacters(in: .whitespaces)
}

/// An agent's message split at its effects: Markdown, the Markdown its
/// bubbles wrap, the screen effect it asks for, and the next message it
/// suggests. No directive is left in the Markdown, so none shows as written.
public struct AgentMessage: Hashable, Sendable {
    public enum Part: Hashable, Sendable {
        case markdown([MarkdownBlock])
        case bubble(BubbleEffect, [MarkdownBlock])
        case interaction(AgentInteraction)
        case cue(InteractionCue)
        /// A row of action buttons (`ActionButton`), the first the primary.
        case buttons([ActionButton])
    }

    public var parts: [Part]
    /// The first screen effect the message asks for; later ones are dropped.
    public var screen: ScreenEffect?
    /// The messages the agent suggests the person send next, best first:
    /// the first `NextDirective.maxOffered` distinct `::next` lines' with text.
    public var nextSteps: [String]

    /// The main suggestion, the first.
    public var next: String? { nextSteps.first }

    /// All persistent interactions parsed from this message, in order.
    public var interactions: [AgentInteraction] {
        parts.compactMap { if case let .interaction(item) = $0 { item } else { nil } }
    }

    /// Whether this message contains at least one persistent interaction block.
    public var hasInteraction: Bool {
        parts.contains { if case .interaction = $0 { true } else { false } }
    }

    /// All semantic cues parsed from this message, in order.
    public var cues: [InteractionCue] {
        parts.compactMap { if case let .cue(item) = $0 { item } else { nil } }
    }

    /// All playable semantic cues in this message: explicit `::cue` lines plus
    /// each interaction block's cue, in order of appearance.
    public var allCues: [InteractionCue] {
        parts.compactMap { part in
            switch part {
            case let .cue(item): item
            case let .interaction(interaction): interaction.cue
            case .markdown, .bubble, .buttons: nil
            }
        }
    }

    /// The action buttons the message draws, in order, across its rows.
    public var buttons: [ActionButton] {
        parts.flatMap { part -> [ActionButton] in if case let .buttons(row) = part { row } else { [] } }
    }

    /// Bubbles per message; later ones show their Markdown without effect.
    public static let maxBubbles = 8

    public init(parts: [Part], screen: ScreenEffect? = nil, nextSteps: [String] = []) {
        self.parts = parts
        self.screen = screen
        self.nextSteps = nextSteps
    }

    /// How many bubbles play in the message.
    public var bubbles: Int {
        bubbleEffects.count
    }

    /// The effect of each bubble that plays, in order.
    public var bubbleEffects: [BubbleEffect] {
        parts.compactMap { if case let .bubble(effect, _) = $0 { effect } else { nil } }
    }

    /// The message's words in brief, for the effects that draw them: its
    /// first paragraph's, without Markdown, at most `limit` characters.
    public func gist(limit: Int = 48) -> String {
        let paragraph = parts.lazy.flatMap { part -> [MarkdownBlock] in
            switch part {
            case let .markdown(blocks), let .bubble(_, blocks): blocks
            case .interaction, .cue, .buttons: []
            }
        }
        .compactMap { block -> String? in if case let .paragraph(text) = block { text } else { nil } }
        .first
        guard let paragraph else { return "" }
        let words = InlineMarkdown.plain(paragraph)
            .map { $0.isNewline ? " " : $0 }
            .filter { !$0.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) } }
        return String(String(words).trimmingCharacters(in: .whitespaces).prefix(limit))
    }

    /// A reply flattened to one line, as a list row shows the computer's
    /// excerpt of it, without the directives the chat plays: effect names
    /// and `:::` are dropped, size spans keep only their words, action
    /// buttons keep only their labels, and a suggested next message, which
    /// ends a reply, goes with its `::next`.
    public static func rowLine(_ line: String) -> String {
        let words = ActionButton.labels(in: line).split(separator: " ", omittingEmptySubsequences: true)
            .prefix { $0 != "::next" && !$0.hasPrefix("::next[") }
            .filter { word in
                let token = String(word)
                return token != ":::"
                    && token != "::cue"
                    && BubbleEffect(opening: token) == nil
                    && ScreenEffect(line: token) == nil
                    && AgentInteraction.opening(token) == nil
            }
        return String(InlineMarkdown.plainSized(words.joined(separator: " ")).characters)
    }

    /// Adds `button` to the row the message ends with, else a row of its
    /// own: blank lines since the last button leave no Markdown, so the
    /// button joins that button's row.
    private mutating func add(_ button: ActionButton) {
        if case var .buttons(row) = parts.last {
            row.append(button)
            parts[parts.count - 1] = .buttons(row)
        } else {
            parts.append(.buttons([button]))
        }
    }

    /// Splits an agent's `text` at its effects. A `:::` inside a code fence
    /// does not close a bubble, and a directive inside one is code; a
    /// bubble still streaming reaches the end of the message. Button lines
    /// with only blank lines between them make one row; past
    /// `ActionButton.maxButtons`, inside a bubble, or to a link prose would
    /// not open, they show as Markdown links, which keep prose's rule.
    public static func parse(_ text: String) -> AgentMessage {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map {
            $0.hasSuffix("\r") ? String($0.dropLast()) : String($0)
        }
        var message = AgentMessage(parts: [])
        var markdown: [String] = []
        var fence: OpenFence?
        var bubbles = 0
        var buttons = 0
        var index = 0
        func flush() {
            let blocks = MarkdownBlock.parse(markdown.joined(separator: "\n"))
            if !blocks.isEmpty { message.parts.append(.markdown(blocks)) }
            markdown.removeAll()
        }
        while index < lines.count {
            let line = lines[index]
            index += 1
            if let open = fence {
                if open.closes(line) { fence = nil }
                markdown.append(line)
            } else if let open = OpenFence(opening: line) {
                fence = open
                markdown.append(line)
            } else if let next = NextDirective(line: line) {
                NextDirective.offer(next.text, to: &message.nextSteps)
            } else if case let .screen(effect) = ChatDirective(line: line) {
                message.screen = message.screen ?? effect
            } else if let cue = InteractionCue(line: line) {
                flush()
                message.parts.append(.cue(cue))
            } else if let (directive, title) = AgentInteraction.opening(line) {
                flush()
                var inner: [String] = []
                var code: OpenFence?
                while index < lines.count {
                    let line = lines[index]
                    index += 1
                    if let open = code {
                        if open.closes(line) { code = nil }
                    } else if ChatDirective.closes(line) {
                        break
                    } else if let next = NextDirective(line: line) {
                        NextDirective.offer(next.text, to: &message.nextSteps)
                        continue
                    } else {
                        code = OpenFence(opening: line)
                    }
                    inner.append(line)
                }
                let interaction = AgentInteraction.parse(
                    directive: directive,
                    title: title,
                    inner: inner.joined(separator: "\n")
                )
                message.parts.append(.interaction(interaction))
            } else if case let .bubble(effect, text, closed) = ChatDirective(line: line) {
                flush()
                var inner: [String] = text.isEmpty ? [] : [text]
                // Text beside the effect's name may open a code fence itself.
                var code = closed ? nil : OpenFence(opening: text)
                while !closed, index < lines.count {
                    let line = lines[index]
                    index += 1
                    if let open = code {
                        if open.closes(line) { code = nil }
                    } else if let end = ChatDirective.bubbleEnd(line) {
                        if !end.isEmpty { inner.append(end) }
                        break
                    } else if let screen = ScreenEffect(line: line) {
                        message.screen = message.screen ?? screen
                        continue
                    } else if let next = NextDirective(line: line) {
                        NextDirective.offer(next.text, to: &message.nextSteps)
                        continue
                    } else if let button = ActionButton(line: line) {
                        inner.append(button.markdown)
                        continue
                    } else {
                        code = OpenFence(opening: line)
                    }
                    inner.append(line)
                }
                let blocks = MarkdownBlock.parse(inner.joined(separator: "\n"))
                guard !blocks.isEmpty else { continue }
                if bubbles < maxBubbles {
                    bubbles += 1
                    message.parts.append(.bubble(effect, blocks))
                } else {
                    message.parts.append(.markdown(blocks))
                }
            } else if let button = ActionButton(line: line) {
                // Past the cap, or to a link prose would not open (as
                // `javascript:` or `file:`), it shows as prose shows the link.
                guard buttons < ActionButton.maxButtons, button.link != nil else {
                    markdown.append(button.markdown)
                    continue
                }
                buttons += 1
                flush()
                message.add(button)
            } else {
                markdown.append(line)
            }
        }
        flush()
        return message
    }
}
