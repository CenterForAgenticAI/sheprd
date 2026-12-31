import Foundation

/// The status line of a chat's row: what its glyph, words, rail, and button
/// say of where the chat stands. `ChatStatusLine.of` decides it once for
/// Home's UIKit rows and the SwiftUI ones alike, in the words and by the
/// rules of Android's `ChatRowStatus`.
public struct ChatStatusLine: Hashable, Sendable {
    /// The mark before the words.
    public enum Glyph: String, CaseIterable, Hashable, Sendable {
        /// The turning orbit.
        case working
        /// A dot: it waits on the person.
        case blocked
        /// A cross.
        case failed
        /// A ring with a small dot: the turn ended, something still runs.
        case background
        /// A dot: it finished, and nobody has read it yet.
        case finished
        /// A dashed ring.
        case starting
        /// A ring.
        case idle
        /// A ringed check: a managed agent is done, and its caller knows.
        case reported
    }

    /// The time the words go on with.
    public enum Clock: Hashable, Sendable {
        case none
        /// The turn running since then, counting up.
        case running(since: Date)
        /// How long ago it last answered.
        case ago(Date)
    }

    /// The button under the row.
    public enum Action: Hashable, Sendable {
        /// Opens the chat, where the sign-in card is.
        case signIn
        case restart
        /// A restart is on its way; the button is off.
        case restarting

        public var title: String {
            switch self {
            case .signIn: "Sign in"
            case .restart: "Restart agent"
            case .restarting: "Restarting…"
            }
        }

        public var isEnabled: Bool { self != .restarting }
    }

    public var glyph: Glyph
    public var words: String
    public var clock = Clock.none
    /// The status whose ink the words are in; `nil` for secondary text.
    public var tone: Home.AgentStatus?
    /// The status whose color the leading rail has; `nil` for no rail.
    public var rail: Home.AgentStatus?
    /// The rail is dashed: only background work goes on.
    public var dashedRail = false
    public var action: Action?
    /// An unread turn can be finished while its background work still runs.
    private var stillRunning = false

    /// Whether the line says the row's time, so nothing trails the title.
    public var carriesTime: Bool { clock != .none }

    /// The whole line at `now`: "Working · 4m 12s", "Finished 3m ago".
    public func text(at now: Date) -> String {
        switch clock {
        case .none: words
        case let .running(start): "\(words) · \(Self.elapsed(now.timeIntervalSince(start)))"
        case let .ago(date): "\(words)\(glyph == .finished || glyph == .reported ? "" : " ·") \(Self.ago(now.timeIntervalSince(date)))"
        }
    }

    /// The words as VoiceOver reads them, without a time that moves on.
    public var spokenWords: String { words.replacingOccurrences(of: " · ", with: ", ") }

    /// A turn's time: "42s", "4m 12s", "1h 2m".
    static func elapsed(_ seconds: TimeInterval) -> String {
        let total = Int(max(seconds, 0))
        return switch total {
        case 3600...: "\(total / 3600)h \(total / 60 % 60)m"
        case 60...: "\(total / 60)m \(total % 60)s"
        default: "\(total)s"
        }
    }

    /// How long ago something was: "just now", "3m ago", "2h ago", "5d ago".
    static func ago(_ seconds: TimeInterval) -> String {
        let total = Int(max(seconds, 0))
        return switch total {
        case 86400...: "\(total / 86400)d ago"
        case 3600...: "\(total / 3600)h ago"
        case 60...: "\(total / 60)m ago"
        default: "just now"
        }
    }
}

extension ChatStatusLine {
    /// This line as the short one a managed agent has under its caller:
    /// done means its caller has the answer, and a tap does the rest.
    public var worker: ChatStatusLine {
        var line = self
        line.rail = nil
        line.dashedRail = false
        line.action = nil
        switch glyph {
        case .idle, .finished:
            guard glyph == .finished || carriesTime else { break }
            line.tone = nil
            // Its caller hears once what it left running ends.
            if stillRunning {
                line.glyph = .background
                break
            }
            line.glyph = .reported
            line.words = "Reported"
        case .blocked:
            line.words = action == .signIn ? "Needs sign-in" : "Needs you"
        case .failed:
            line.words = "Failed"
        case .working, .background, .starting, .reported:
            break
        }
        return line
    }

    /// The line of a chat at rest while `count` agents it manages work.
    public static func waiting(on count: Int) -> ChatStatusLine {
        ChatStatusLine(glyph: .background, words: count == 1 ? "Waiting on 1 agent" : "Waiting on \(count) agents", tone: .working)
    }

    /// What `chat`'s row says. `answered` when this phone answered its
    /// question and the answer is on its way, `restarting` when it asked
    /// the agent to start again, and `lastAnswer` when the agent last
    /// answered, if known.
    public static func of(
        _ chat: Home.ChatRow, answered: Bool = false, restarting: Bool = false, lastAnswer: Date? = nil
    ) -> ChatStatusLine {
        let summary = chat.summary
        switch standing(of: chat, answered: answered) {
        case .working?:
            let started = summary?.turnStartedMs.map { Date(timeIntervalSince1970: Double($0) / 1000) }
            return ChatStatusLine(
                glyph: .working, words: "Working", clock: started.map { .running(since: $0) } ?? .none,
                tone: .working, rail: .working
            )
        case .asking?:
            return ChatStatusLine(glyph: .blocked, words: "Question · needs an answer", tone: .blocked, rail: .blocked)
        case .signIn?:
            return ChatStatusLine(glyph: .blocked, words: "Sign in to continue", tone: .blocked, rail: .blocked, action: .signIn)
        case .failed?:
            let action: Action? = summary?.status.restarts == true ? (restarting ? .restarting : .restart) : nil
            let why = summary?.status.message.flatMap(start(of:))
            return ChatStatusLine(
                glyph: .failed, words: why.map { "Failed · \($0)" } ?? "Failed", tone: .blocked, rail: .blocked, action: action
            )
        case .starting?:
            return ChatStatusLine(glyph: .starting, words: "Starting…")
        case .idle?, .exited?:
            return settled(chat, lastAnswer: lastAnswer)
        case .other?, nil:
            return ChatStatusLine(glyph: .blocked, words: "Needs you", tone: .blocked, rail: .blocked)
        }
    }

    /// The line of a chat between turns: unread, at rest, or with work it
    /// started still running.
    private static func settled(_ chat: Home.ChatRow, lastAnswer: Date?) -> ChatStatusLine {
        let finished = chat.unread == true || chat.status == .done
        let words = finished ? "Finished" : "Idle"
        if let running = chat.summary?.running, running > 0 {
            return ChatStatusLine(
                glyph: finished ? .finished : .background, words: "\(words) · \(running) still running", tone: finished ? .done : nil,
                rail: finished ? .done : .working, dashedRail: !finished, stillRunning: true
            )
        }
        return ChatStatusLine(
            glyph: finished ? .finished : .idle, words: words, clock: lastAnswer.map { .ago($0) } ?? .none,
            tone: finished ? .done : nil, rail: finished ? .done : nil
        )
    }

    /// Where `chat` stands: as its computer says, else, from an older
    /// computer or a standing this app does not know, as its question and
    /// statuses tell. `nil` when it needs the person and nothing says why.
    private static func standing(of chat: Home.ChatRow, answered: Bool) -> Home.Standing? {
        let summary = chat.summary
        if summary?.question != nil { return answered ? .working : .asking }
        // A transcript still on its way reads as starting; the pane's status
        // is older but real.
        let starting = summary?.connected == true ? .starting : standing(of: chat.status)
        if let known = summary?.standing, known != .other { return known == .starting ? starting : known }
        switch summary?.status {
        case .working?: return .working
        case .failed?: return .failed
        case .starting?: return starting
        // The pane's own status may know more than a transcript at rest.
        case .idle?, .exited?:
            switch chat.status {
            case .blocked: return nil
            // It keeps its working mark while only background work goes on.
            case .working: return summary?.stillRunning == true ? .idle : .working
            case .idle, .done, .unknown: return .idle
            }
        case nil: return standing(of: chat.status)
        }
    }

    /// Where a chat with no transcript yet stands, by its pane's status.
    private static func standing(of status: Home.AgentStatus) -> Home.Standing? {
        switch status {
        case .blocked: nil
        case .working: .working
        case .idle, .done: .idle
        case .unknown: .starting
        }
    }

    /// The start of an agent's `message` on one line; `nil` when blank.
    private static func start(of message: String) -> String? {
        let start = message.trimmingCharacters(in: .whitespacesAndNewlines).prefix(longestFailure)
        let line = start.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return line.isEmpty ? nil : line
    }

    /// The longest start of a failure's message a row keeps; the row cuts it
    /// to its width.
    private static let longestFailure = 200
}
