import Foundation

/// An agent picked while the chat's agent answered, which the chat hands
/// the conversation to once that turn ends, for the next prompt.
public struct NextAgent: Hashable, Sendable {
    public let agent: String
    /// When the turn it was picked during began, so a later turn does not
    /// show it again.
    public let turnStartedMs: UInt64?

    /// The pick of `agent` during the turn `transcript` is running; `nil`
    /// when no turn runs, so the switch happens at once.
    public init?(picking agent: String, in transcript: Transcript) {
        guard transcript.answering else { return nil }
        self.agent = agent
        turnStartedMs = transcript.turn?.startedMs
    }

    /// The agent still waiting in `transcript`: `nil` once the turn ended
    /// or the chat runs it.
    public func waiting(in transcript: Transcript) -> String? {
        guard transcript.answering, transcript.turn?.startedMs == turnStartedMs,
              transcript.harnesses?.current != agent else { return nil }
        return agent
    }
}
