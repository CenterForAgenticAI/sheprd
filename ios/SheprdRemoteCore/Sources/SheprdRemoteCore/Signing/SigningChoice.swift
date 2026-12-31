/// The choice as this device knows it, and the computers it still has to
/// tell of one made here.
///
/// A computer here may be any host of the fleet, whose record whatever runs
/// there can edit. So what one says is shown, and passed on only when it has
/// the others ask; a choice to stop asking goes no further than from the
/// device the person made it on.
struct SigningChoice: Codable, Equatable {
    /// The latest one known: made here, or heard from a computer.
    private(set) var mode = SigningMode()
    /// Made here, by the computer that has not heard it yet.
    private(set) var owed: [String: SigningMode] = [:]

    /// Later than all `heard`, which the person saw. One of those from the
    /// future counts as now: dated past it, this choice would beat one the
    /// person makes elsewhere before a computer that is away hears of this.
    mutating func choose(_ approval: SigningApproval, now: UInt64, devices: [String], heard: [SigningMode]) {
        let last = heard.map { $0.made(by: now).updatedMs }.reduce(mode.updatedMs, max)
        let after = last == .max ? last : last + 1
        mode = SigningMode(approval, updatedMs: max(now, after))
        owed = Dictionary(devices.map { ($0, mode) }) { first, _ in first }
    }

    /// Takes in what `device` said, and answers what to tell it, if anything.
    mutating func hear(_ theirs: SigningMode, from device: String, now: UInt64) -> SigningMode? {
        if let mine = owed[device] {
            if mine.approval != theirs.approval, mine.latest(theirs) == mine { return mine }
            // It has the same, or a later one of its own.
            owed[device] = nil
        }
        let known = mode.made(by: now)
        let behind = known.approval == .ask && theirs.approval == .atOnce && theirs.updatedMs < known.updatedMs
        mode = known.latest(theirs.made(by: now))
        return behind ? known : nil
    }

    /// `device` was told `told`. A choice made meanwhile is still owed.
    mutating func heard(_ told: SigningMode, by device: String) {
        if owed[device] == told { owed[device] = nil }
    }

    /// Computers no longer paired are owed nothing.
    mutating func keep(_ devices: Set<String>) {
        owed = owed.filter { devices.contains($0.key) }
    }
}
