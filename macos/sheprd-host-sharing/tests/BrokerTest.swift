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
        let output = Pipe()
        let status = Process()
        status.executableURL = URL(fileURLWithPath: "/usr/bin/csrutil")
        status.arguments = ["status"]
        status.standardOutput = output
        try status.run()
        let text = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        status.waitUntilExit()
        print(text, terminator: "")
        return text.contains("status: disabled")
    }

    static func test() throws {
        setvbuf(stdout, nil, _IOLBF, 0)
        let team = try Broker.team.get()
        precondition(team == nil)
        print("A build without a certificate knows it has none.")

        let parent = try Broker.process(me, ["answer"], team: nil)
        try parent.run()
        parent.waitUntilExit()
        precondition(parent.terminationReason == .exit && parent.terminationStatus == 0)

        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        // Someone else's program under the broker's name, signed with its ID.
        let forged = folder.appendingPathComponent("sheprd-machine-broker")
        try FileManager.default.copyItem(at: me, to: forged)
        let sign = Process()
        sign.executableURL = URL(fileURLWithPath: "/usr/bin/codesign")
        sign.arguments = ["--force", "--sign", "-", "--identifier", "sheprd-machine-broker", forged.path]
        sign.standardError = FileHandle.nullDevice
        try sign.run()
        sign.waitUntilExit()
        precondition(sign.terminationStatus == 0)
        for (team, runs) in [(nil, true), ("ABCDE12345", false)] as [(String?, Bool)] {
            let made = folder.appendingPathComponent("made-\(runs)")
            let child = try Broker.process(forged, ["touch", made.path], team: team)
            try child.run()
            child.waitUntilExit()
            let ran = FileManager.default.fileExists(atPath: made.path)
            // macOS does not hold programs to a launch requirement without it.
            if !runs, ran, try unprotected() {
                print("NOT CHECKED: this Mac has no System Integrity Protection to refuse a forged broker.")
                return
            }
            let ended = "ran \(ran), reason \(child.terminationReason.rawValue), status \(child.terminationStatus)"
            precondition(ran == runs, "Forged broker, team \(team ?? "none"): \(ended)")
            precondition(Broker.refused(child) != runs, "Forged broker, team \(team ?? "none"): \(ended)")
        }
        print("A program the team did not sign never runs.")
    }
}
