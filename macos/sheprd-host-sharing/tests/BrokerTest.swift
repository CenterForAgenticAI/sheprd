// Starts copies of this test the way the app starts its broker. Needs no
// permissions: it asks macOS who is responsible, not to see the screen.
import Darwin
import Foundation

func responsible(for process: pid_t) -> pid_t {
    typealias Lookup = @convention(c) (pid_t) -> pid_t
    let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid")!
    return unsafeBitCast(symbol, to: Lookup.self)(process)
}

@main struct BrokerTest {
    static let me = Bundle.main.executableURL!

    static func main() throws {
        alarm(30)
        switch CommandLine.arguments.dropFirst().first {
        case "touch": FileManager.default.createFile(atPath: CommandLine.arguments[2], contents: nil)
        case "wait": _ = FileHandle.standardInput.readDataToEndOfFile()
        case "answer": try answer()
        default: try test()
        }
    }

    /// Runs where this process answers for its children, as the app does.
    static func answer() throws {
        precondition(responsible(for: getpid()) == getpid())
        let plain = Process()
        plain.executableURL = me
        plain.arguments = ["wait"]
        for (child, own) in [(plain, false), (try Broker.process(me, ["wait"], team: nil), true)] {
            let input = Pipe()
            child.standardInput = input
            try child.run()
            precondition(responsible(for: child.processIdentifier) == (own ? child.processIdentifier : getpid()))
            try input.fileHandleForWriting.close()
            child.waitUntilExit()
        }
        print("The broker answers for itself, not with this app's permissions.")
    }

    /// Whether System Integrity Protection is off, as in some CI virtual Macs.
    static func unprotected() throws -> Bool {
        let text = try finish("/usr/bin/csrutil", ["status"])
        print(text, terminator: "")
        return text.contains("status: disabled")
    }

    static func test() throws {
        setvbuf(stdout, nil, _IOLBF, 0)
        let own = try Broker.team.get()
        precondition(own == nil)
        print("A build without a certificate knows it has none.")

        let parent = try Broker.process(me, ["answer"], team: nil)
        try parent.run()
        parent.waitUntilExit()
        precondition(parent.terminationReason == .exit && parent.terminationStatus == 0)

        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        // Someone else's program under the broker's name and the team's ID.
        let forged = folder.appendingPathComponent("sheprd-machine-broker")
        try FileManager.default.copyItem(at: me, to: forged)
        let team = "ABCDE12345"
        try finish("/usr/bin/codesign", ["--force", "--sign", "-", "--identifier", "sheprd-machine-broker",
                                         "--team-identifier", team, forged.path])
        do {
            _ = try Broker.process(forged, [], team: team)
            preconditionFailure("A forged broker was accepted")
        } catch let refused as BrokerRefused {
            precondition(refused.reason == BrokerRefused.unverified.reason)
        }
        print("A program without the team's certificate is refused, whatever it claims.")

        // One that replaced the broker after that. This one claims no team, as
        // macOS never starts one that lies about it, with or without a rule.
        try finish("/usr/bin/codesign", ["--force", "--sign", "-", "--identifier", "sheprd-machine-broker", forged.path])
        let made = folder.appendingPathComponent("made")
        let late = try Broker.process(forged, ["touch", made.path], team: nil)
        try Broker.require(team, of: late)
        try late.run()
        late.waitUntilExit()
        let ran = FileManager.default.fileExists(atPath: made.path)
        // macOS does not hold programs to a launch requirement without it.
        if ran, try unprotected() {
            print("NOT CHECKED: this Mac has no System Integrity Protection to refuse a forged broker.")
            return
        }
        let ended = "ran \(ran), reason \(late.terminationReason.rawValue), status \(late.terminationStatus)"
        precondition(!ran && Broker.refused(late), "Forged broker: \(ended)")
        print("macOS itself refuses one that replaced the broker.")
    }

    @discardableResult
    static func finish(_ program: String, _ arguments: [String]) throws -> String {
        let process = Process(), output = Pipe()
        process.executableURL = URL(fileURLWithPath: program)
        process.arguments = arguments
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        let said = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        precondition(process.terminationStatus == 0)
        return String(decoding: said, as: UTF8.self)
    }
}
