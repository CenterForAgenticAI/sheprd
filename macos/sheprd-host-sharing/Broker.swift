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
    /// team, that this team signed.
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
        if let team {
            try verify(executable, team: team)
            try require(team, of: process)
        }
        return process
    }

    /// Refuses a file without the team's certificate, also on a Mac without
    /// System Integrity Protection, which starts what `require` forbids.
    static func verify(_ executable: URL, team: String) throws {
        var file: SecStaticCode?
        let all = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSStrictValidate)
        guard SecStaticCodeCreateWithPath(executable as CFURL, [], &file) == errSecSuccess, let file,
              SecStaticCodeCheckValidity(file, all, try requirement(signed(by: team) + " and identifier \"\(name)\"")) == errSecSuccess
        else { throw BrokerRefused.unverified }
    }

    /// Has macOS kill it before its first instruction unless the team signed
    /// it: the file may be another by the time it starts. Checking it once
    /// started is too late, as another program could have let it run by then,
    /// and have it turn into the real one.
    static func require(_ team: String, of process: Process) throws {
        guard #available(macOS 14.4, *) else { throw BrokerRefused(reason: "Update to macOS 14.4 or later to share this Mac.") }
        process.launchRequirement = try .allOf {
            TeamIdentifier(team)
            SigningIdentifier(name)
        }
    }

    /// Whether macOS killed it, as it does one the team did not sign.
    static func refused(_ ended: Process) -> Bool {
        ended.terminationReason == .uncaughtSignal && ended.terminationStatus == SIGKILL
    }

    private static let name = "sheprd-machine-broker"

    private static func signed(by team: String) -> String {
        "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\""
    }

    private static func requirement(_ words: String) throws -> SecRequirement {
        var parsed: SecRequirement?
        guard SecRequirementCreateWithString(words as CFString, [], &parsed) == errSecSuccess, let parsed
        else { throw BrokerRefused.unverified }
        return parsed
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
            words = signed(by: team)
        }
        guard SecCodeCheckValidity(code, [], try requirement(words)) == errSecSuccess else { throw BrokerRefused.unverified }
        return team
    }
}
