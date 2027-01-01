import Foundation

/// What a chat command should change in the transcript, so the phone can
/// show it at once and know when the computer has caught up. A prompt has
/// its own outgoing row, and a cancel has nothing to show.
public enum Expected: Hashable, Sendable {
    case mode(String)
    case option(id: String, value: ChatCommand.OptionValue)
    case autoAccept(Bool)
    case answer(PermissionId)
    case unqueue(UUID)
    case agent(String)
    /// The agent starts again after it stopped.
    case restart
    /// The role the next prompt is sent in, or none.
    case role(AgentRole?)
    /// When the agent is stopped by this phone's clock, or that it is not.
    case timeLimit(TimeLimit?)

    /// How far apart the clocks of the phone and the computer may be for a
    /// limit to count as the one asked for: less than half of the smallest
    /// step between two limits.
    static let clockSlackMs: UInt64 = 5 * 60 * 1000

    /// Which setting it changes: a newer command for the same one
    /// replaces an older one still on its way.
    public enum Slot: Hashable, Sendable {
        case mode
        case option(String)
        case autoAccept
        case answer(PermissionId)
        case unqueue(UUID)
        case agent
        case restart
        case role
        case timeLimit
    }

    public init?(_ command: ChatCommand) {
        switch command {
        case let .setMode(id): self = .mode(id)
        case let .setOption(id, value): self = .option(id: id, value: value)
        case let .setAutoAccept(on): self = .autoAccept(on)
        case let .answer(permission, _), let .answerQuestion(permission, _), let .answerWithFile(permission, _, _, _): self = .answer(permission)
        case let .unqueue(id): self = .unqueue(id)
        case let .setAgent(agent): self = .agent(agent)
        case .restart: self = .restart
        case let .setRole(role): self = .role(role?.role)
        case let .setTimeLimit(seconds):
            self = .timeLimit(seconds.map { TimeLimit(endsMs: UInt64((Date.now.timeIntervalSince1970 + Double($0)) * 1000)) })
        case let .extendTimeLimit(limit): self = .timeLimit(limit.extended())
        // A scheduled switch shows only once the turn ends, which may take
        // longer than a change is waited for (`NextAgent` shows it meanwhile).
        case .editQueued, .prompt, .cancel, .stopActivity, .runCommand, .sendNow, .setDraft, .startAuth, .submitAuthCode, .cancelAuth, .switchAgentWhenIdle: return nil
        }
    }

    public var slot: Slot {
        switch self {
        case .mode: .mode
        case let .option(id, _): .option(id)
        case .autoAccept: .autoAccept
        case let .answer(permission): .answer(permission)
        case let .unqueue(id): .unqueue(id)
        case .agent: .agent
        case .restart: .restart
        case .role: .role
        case .timeLimit: .timeLimit
        }
    }

    /// Whether the transcript already shows the change.
    public func shown(in transcript: Transcript) -> Bool {
        switch self {
        case let .mode(id):
            return transcript.modes?.current == id
        case let .option(id, value):
            guard let option = transcript.options.first(where: { $0.id == id }) else { return false }
            switch (option.kind, value) {
            case let (.select(_, current), .choice(wanted)): return current == wanted
            case let (.toggle(current), .toggle(wanted)): return current == wanted
            default: return false
            }
        case let .autoAccept(on):
            return transcript.autoAccept == on
        case let .answer(permission):
            return !transcript.permissions.contains { $0.id == permission }
        case let .unqueue(id):
            return !transcript.queued.contains { $0.id == id }
        case let .agent(agent):
            return transcript.harnesses?.current == agent
        case .restart:
            return !transcript.status.stopped
        case let .role(role):
            return transcript.roles?.current?.id == role?.id
        case let .timeLimit(wanted):
            guard let wanted, let limit = transcript.timeLimit else { return wanted == nil && transcript.timeLimit == nil }
            let apart = max(limit.endsMs, wanted.endsMs) - min(limit.endsMs, wanted.endsMs)
            return !limit.reached && apart < Self.clockSlackMs
        }
    }

    /// Whether the computer's answer alone says the change was made, when the
    /// chat does not come to show it as this phone expects: the computer's
    /// clock may be too far from this one's to tell a limit by.
    public var answerSuffices: Bool {
        switch self {
        case .timeLimit: true
        case .mode, .option, .autoAccept, .answer, .unqueue, .agent, .restart, .role: false
        }
    }

    /// Whether a list's `summary` of the chat already shows the change:
    /// only what a row can send, an answer or a restart.
    public func shown(in summary: Home.Summary?) -> Bool {
        switch self {
        case let .answer(permission): summary?.question?.id != permission
        case .restart: summary?.status.stopped == false
        case .mode, .option, .autoAccept, .unqueue, .agent, .role, .timeLimit: false
        }
    }

    /// Shows the change in `transcript` before the computer confirms it.
    public func apply(to transcript: inout Transcript) {
        switch self {
        case let .mode(id):
            guard transcript.modes?.available.contains(where: { $0.id == id }) == true else { return }
            transcript.modes?.current = id
        case let .option(id, value):
            guard let index = transcript.options.firstIndex(where: { $0.id == id }) else { return }
            switch (transcript.options[index].kind, value) {
            case let (.select(choices, _), .choice(wanted)) where choices.contains(where: { $0.id == wanted }):
                transcript.options[index].kind = .select(choices: choices, current: wanted)
            case let (.toggle, .toggle(wanted)):
                transcript.options[index].kind = .toggle(current: wanted)
            default:
                break
            }
        case let .autoAccept(on):
            transcript.autoAccept = on
        case let .answer(permission):
            transcript.permissions.removeAll { $0.id == permission }
        case let .unqueue(id):
            transcript.queued.removeAll { $0.id == id }
        case let .agent(agent):
            guard transcript.harnesses?.available.contains(agent) == true else { return }
            transcript.harnesses?.current = agent
        case .restart:
            if transcript.status.stopped { transcript.status = .starting }
        case let .role(role):
            transcript.roles?.stretches.append(RoleStretch(after: transcript.entries.last?.id, role: role))
        case let .timeLimit(limit):
            transcript.timeLimit = limit
        }
    }
}
