/// The choice as this device knows it, and the computers it still has to
/// tell of one made here.
///
/// A computer here may be any host of the fleet, whose record whatever runs
/// there can edit. So what one says is shown, and passed on only when it has
/// the others ask; a choice to stop asking goes no further than from the
/// device the person made it on. That the phone signs is only ever chosen here:
/// it takes the shared key from every computer.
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
        // Less strict, from the future: made up, or by a clock ahead whose
        // time then comes. It never stands over a stricter choice.
        let early = theirs.updatedMs > now
        if let mine = owed[device] {
            if theirs.approval < mine.approval, early { return mine.dated(as: theirs) }
            if mine.approval != theirs.approval, mine.latest(theirs) == mine { return mine }
            // It has the same, or a later one of its own.
            owed[device] = nil
        }
        mode = mode.made(by: now)
        if theirs.approval < mode.approval {
            if early { return mode.dated(as: theirs) }
            if theirs.updatedMs < mode.updatedMs { return mode }
        }
        // Another device had it set up; this one shows that, and passes
        // nothing on.
        if theirs.approval == .phone { return nil }
        // To ask, from the future: that computer asks, which harms nothing.
        // Taken as made now, it would beat the person's choice at each
        // answer, so it is followed once its time came.
        if theirs.updatedMs <= now { mode = mode.latest(theirs) }
        return nil
    }

    /// `device` was told `told`. A choice made meanwhile is still owed.
    mutating func heard(_ told: SigningMode, by device: String) {
        guard let mine = owed[device], mine.approval == told.approval, mine.updatedMs <= told.updatedMs else { return }
        owed[device] = nil
    }

    /// Computers no longer paired are owed nothing.
    mutating func keep(_ devices: Set<String>) {
        owed = owed.filter { devices.contains($0.key) }
    }
}
