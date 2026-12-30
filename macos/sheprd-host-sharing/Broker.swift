import Darwin
import Foundation
import Security

/// Who may be the broker. Anyone can copy this app, signature and all, beside
/// a program of their own, so where the broker was found proves nothing.
enum Signature {
    /// What the broker must satisfy, or nil in a build no Apple certificate
    /// signed. Read once, early: an update of Sheprd replaces this app's file
    /// while it runs, after which it could no longer vouch for itself.
    static let broker = Result { try peer(of: running(nil), named: "sheprd-machine-broker") }

    /// What a program `name` of the same team as `code` satisfies.
    static func peer(of code: SecCode, named name: String) throws -> String? {
        var file: SecStaticCode?
        var found: CFDictionary?
        guard SecCodeCopyStaticCode(code, [], &file) == errSecSuccess, let file,
              SecCodeCopySigningInformation(file, SecCSFlags(rawValue: kSecCSSigningInformation), &found) == errSecSuccess
        else { throw Refusal.failed("Cannot read this app's signature") }
        // This came from the file, which may no longer be what runs. Hold the
        // running code to it, so another file cannot lend its team or lack of one.
        guard let team = (found as? [CFString: Any])?[kSecCodeInfoTeamIdentifier] as? String else {
            try check(code, "! anchor apple generic")
            return nil
        }
        guard !team.isEmpty, team.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) })
        else { throw Refusal.failed("Unexpected team identifier") }
        let signed = "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\""
        try check(code, signed)
        return signed + " and identifier \"\(name)\""
    }

    /// The code of a process, or of this one.
    static func running(_ process: pid_t?) throws -> SecCode {
        var code: SecCode?
        let status = if let process {
            SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributePid: process] as CFDictionary, [], &code)
        } else { SecCodeCopySelf([], &code) }
        guard status == errSecSuccess, let code else { throw Refusal.failed("Cannot find a program's signature") }
        return code
    }

    static func check(_ code: SecCode, _ requirement: String) throws {
        var parsed: SecRequirement?
        guard SecRequirementCreateWithString(requirement as CFString, [], &parsed) == errSecSuccess, let parsed,
              SecCodeCheckValidity(code, [], parsed) == errSecSuccess
        else { throw Refusal.failed("A program is not signed as expected") }
    }
}

/// The broker as a child that does not act with this app's permissions, and
/// that runs nothing until its signature was checked. Foundation's Process
/// can do neither.
final class BrokerProcess: @unchecked Sendable {
    /// Set these before `run`. Without them the child reads and writes nothing.
    var standardInput: Pipe?
    var standardOutput: Pipe?
    var terminationHandler: ((BrokerProcess) -> Void)?

    private let executable: URL
    private let arguments: [String]
    private let requirement: String?
    private let lock = NSLock()
    private let ended = DispatchGroup()
    private var child: pid_t = 0
    private var status: Int32 = 0
    private var watch: DispatchSourceProcess?

    init(_ executable: URL, _ arguments: [String], requirement: String?) {
        self.executable = executable
        self.arguments = arguments
        self.requirement = requirement
    }

    var isRunning: Bool { lock.withLock { child != 0 } }
    /// The exit code, or the signal that ended it. Read it after the end.
    var terminationStatus: Int32 { lock.withLock { status & 0x7f == 0 ? (status >> 8) & 0xff : status & 0x7f } }
    var processIdentifier: pid_t { lock.withLock { child } }

    func run() throws {
        let started = try spawn()
        do {
            // Suspended and not yet waited for, so this ID is still that child's.
            if let requirement { try Signature.check(Signature.running(started), requirement) }
        } catch {
            kill(started, SIGKILL)
            _ = Self.reap(started)
            throw error
        }
        lock.withLock { child = started }
        ended.enter()
        let source = DispatchSource.makeProcessSource(identifier: started, eventMask: .exit, queue: .global())
        // Holds this object until the child ends, as its handler must be told.
        source.setEventHandler { self.finish() }
        watch = source
        source.resume()
        kill(started, SIGCONT)
        // The child has its own; only then does either side see the other close.
        try? standardInput?.fileHandleForReading.close()
        try? standardOutput?.fileHandleForWriting.close()
    }

    func terminate() { lock.withLock { if child != 0 { kill(child, SIGTERM) } } }

    func waitUntilExit() { ended.wait() }

    private func finish() {
        lock.withLock {
            status = Self.reap(child)
            child = 0
        }
        watch?.cancel()
        watch = nil
        ended.leave()
        terminationHandler?(self)
    }

    private static func reap(_ child: pid_t) -> Int32 {
        var status: Int32 = 0
        while waitpid(child, &status, 0) < 0 && errno == EINTR {}
        return status
    }

    private func spawn() throws -> pid_t {
        var attributes: posix_spawnattr_t?
        var files: posix_spawn_file_actions_t?
        guard posix_spawnattr_init(&attributes) == 0 else { throw Refusal.failed("Cannot prepare the broker") }
        defer { posix_spawnattr_destroy(&attributes) }
        guard posix_spawn_file_actions_init(&files) == 0 else { throw Refusal.failed("Cannot prepare the broker") }
        defer { posix_spawn_file_actions_destroy(&files) }

        // macOS asks who is responsible for a program, not which program it is:
        // without this a child sees the screen with this app's permission. The
        // call is private, so refuse to start a broker should it ever go.
        typealias Disclaim = @convention(c) (UnsafeMutablePointer<posix_spawnattr_t?>, Int32) -> Int32
        guard let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_spawnattrs_setdisclaim"),
              unsafeBitCast(symbol, to: Disclaim.self)(&attributes, 1) == 0
        else { throw Refusal.failed("Cannot withhold this app's permissions") }

        var defaults = sigset_t(), mask = sigset_t()
        sigfillset(&defaults)
        sigemptyset(&mask)
        let flags = POSIX_SPAWN_START_SUSPENDED | POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK
        var failures = [
            posix_spawnattr_setsigdefault(&attributes, &defaults),
            posix_spawnattr_setsigmask(&attributes, &mask),
            posix_spawnattr_setflags(&attributes, Int16(flags)),
            posix_spawn_file_actions_addinherit_np(&files, STDERR_FILENO),
        ]
        for (pipe, end, target, mode) in [
            (standardInput, standardInput?.fileHandleForReading, STDIN_FILENO, O_RDONLY),
            (standardOutput, standardOutput?.fileHandleForWriting, STDOUT_FILENO, O_WRONLY),
        ] {
            if pipe != nil, let end {
                failures.append(posix_spawn_file_actions_adddup2(&files, end.fileDescriptor, target))
            } else {
                failures.append(posix_spawn_file_actions_addopen(&files, target, "/dev/null", mode, 0))
            }
        }
        guard failures.allSatisfy({ $0 == 0 }) else { throw Refusal.failed("Cannot prepare the broker") }

        var words = ([executable.path] + arguments).map { strdup($0) }
        defer { words.forEach { free($0) } }
        words.append(nil)
        var started: pid_t = 0
        guard posix_spawn(&started, executable.path, &files, &attributes, words, environ) == 0
        else { throw Refusal.failed("Cannot start the broker") }
        return started
    }
}
