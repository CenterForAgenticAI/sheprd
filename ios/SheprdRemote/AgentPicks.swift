import SheprdRemoteCore

/// The agent picks sent to each chat, one after another in the order they
/// were made: a cancel that overtook the pick it cancels would let that
/// pick schedule its switch again.
@MainActor
final class AgentPicks {
    /// The last pick sent to each chat, ended once it has been answered.
    private var chains: [PaneKey: Task<Void, Never>] = [:]
    /// Each chat's newest pick, which alone may clear the next agent shown.
    private var latest: [PaneKey: Int] = [:]
    private var count = 0

    /// Shows `next` as `key`'s next agent at once and queues `command`
    /// behind the picks before it, returning its answer. A failure clears
    /// `next` only while it is still the newest pick.
    func send(
        _ command: ChatCommand,
        next: NextAgent?,
        to key: PaneKey,
        model: AppModel
    ) -> Task<String?, Never> {
        model.nextAgents[key] = next
        count += 1
        let pick = count
        latest[key] = pick
        let previous = chains[key]
        let sending = Task { () -> String? in
            await previous?.value
            let problem = await model.fleet.send(command, to: key)
            if latest[key] == pick {
                latest[key] = nil
                chains[key] = nil
                if problem != nil { model.nextAgents[key] = nil }
            }
            return problem
        }
        chains[key] = Task { _ = await sending.value }
        return sending
    }
}
