import Foundation
import LightweightCodeRequirements
import Security

/// Why macOS or this app would not start the broker, for its owner to read.
struct BrokerRefused: Error {
    let reason: String
    static let unverified = BrokerRefused(reason: "Could not verify Sheprd's broker. Reinstall Sheprd to share this Mac.")
}

/// Starts the broker. Anyone can copy this app, signature and all, beside a
/// program of their own, so where the broker was found proves nothing.
enum Broker {
    /// The team that signed this app, or nil in a build no Apple certificate
    /// signed. Read once, early: an update of Sheprd replaces this app's file
    /// while it runs, after which it could no longer vouch for itself.
    static let team = Result { try ownTeam() }

    /// A broker that will not act with this app's permissions and, given a
    /// team, that macOS kills before its first instruction unless that team
    /// signed it. Checking it once started is too late: another program could
    /// have let it run by then, and have it turn into the real one.
    static func process(_ executable: URL, _ arguments: [String], team: String?) throws -> Process {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments
        // macOS asks who is responsible for a program, not which program it is:
        // without this a child sees the screen with this app's permission. The
        // setting is private, so start no broker should it ever go.
        guard process.responds(to: NSSelectorFromString("setSpawnedProcessDisclaimed:"))
        else { throw BrokerRefused(reason: "This macOS cannot withhold this app's permissions from the broker.") }
        process.setValue(true, forKey: "spawnedProcessDisclaimed")
        guard let team else { return process }
        guard #available(macOS 14.4, *) else { throw BrokerRefused(reason: "Update to macOS 14.4 or later to share this Mac.") }
        process.launchRequirement = try .allOf {
            TeamIdentifier(team)
            SigningIdentifier("sheprd-machine-broker")
        }
        return process
    }

    /// Whether macOS killed it, as it does one the team did not sign.
    static func refused(_ ended: Process) -> Bool {
        ended.terminationReason == .uncaughtSignal && ended.terminationStatus == SIGKILL
    }

    private static func ownTeam() throws -> String? {
        var code: SecCode?
        var file: SecStaticCode?
        var found: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &file) == errSecSuccess, let file,
              SecCodeCopySigningInformation(file, SecCSFlags(rawValue: kSecCSSigningInformation), &found) == errSecSuccess
        else { throw BrokerRefused.unverified }
        let team = (found as? [CFString: Any])?[kSecCodeInfoTeamIdentifier] as? String
        // This came from the file, which may no longer be what runs. Hold the
        // running code to it, so another file cannot lend its team or lack of one.
        var words = "! anchor apple generic"
        if let team {
            guard !team.isEmpty, team.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) })
            else { throw BrokerRefused.unverified }
            words = "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\""
        }
        var requirement: SecRequirement?
        guard SecRequirementCreateWithString(words as CFString, [], &requirement) == errSecSuccess, let requirement,
              SecCodeCheckValidity(code, [], requirement) == errSecSuccess
        else { throw BrokerRefused.unverified }
        return team
    }
}
