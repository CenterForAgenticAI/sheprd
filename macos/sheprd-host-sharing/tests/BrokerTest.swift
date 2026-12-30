// Starts harmless programs the way the app starts its broker. Needs no
// permissions: it asks macOS who is responsible, not to see the screen.
import Darwin
import Foundation

enum Refusal: Error { case failed(String) }

func responsible(for process: pid_t) -> pid_t {
    typealias Lookup = @convention(c) (pid_t) -> pid_t
    let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid")!
    return unsafeBitCast(symbol, to: Lookup.self)(process)
}

@main struct BrokerTest {
    static func main() throws {
        // As the forged broker below, it would leave a file.
        if CommandLine.arguments.count > 1 {
            FileManager.default.createFile(atPath: CommandLine.arguments[1], contents: nil)
            return
        }
        alarm(30)
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let shell = URL(fileURLWithPath: "/bin/sh")

        let echo = BrokerProcess(shell, ["-c", "read -r line; echo \"got $line\"; exit 3"], requirement: nil)
        let input = Pipe(), output = Pipe()
        echo.standardInput = input
        echo.standardOutput = output
        try echo.run()
        try input.fileHandleForWriting.write(contentsOf: Data("it\n".utf8))
        precondition(output.fileHandleForReading.readDataToEndOfFile() == Data("got it\n".utf8))
        echo.waitUntilExit()
        precondition(echo.terminationStatus == 3 && !echo.isRunning)
        print("Pipes and the exit code reach this app.")

        let told = DispatchSemaphore(value: 0)
        let idle = BrokerProcess(URL(fileURLWithPath: "/bin/sleep"), ["20"], requirement: nil)
        idle.terminationHandler = { _ in told.signal() }
        try idle.run()
        precondition(idle.isRunning && responsible(for: idle.processIdentifier) == idle.processIdentifier)
        idle.terminate()
        precondition(told.wait(timeout: .now() + 5) == .success && idle.terminationStatus == SIGTERM)
        print("The broker answers for itself, not with this app's permissions.")

        // A file each would make, were it ever to run.
        let genuine = folder.appendingPathComponent("genuine"), forged = folder.appendingPathComponent("forged")
        let apple = "anchor apple and identifier \"com.apple.touch\""
        let touch = BrokerProcess(URL(fileURLWithPath: "/usr/bin/touch"), [genuine.path], requirement: apple)
        try touch.run()
        touch.waitUntilExit()
        precondition(touch.terminationStatus == 0 && FileManager.default.fileExists(atPath: genuine.path))
        // This test program is a stand-in for one of someone else's.
        let other = BrokerProcess(Bundle.main.executableURL!, [forged.path], requirement: apple)
        var refused = false
        do { try other.run() } catch { refused = true }
        precondition(refused && !other.isRunning)
        precondition(!FileManager.default.fileExists(atPath: forged.path))
        print("A program someone else signed never runs.")

        // Built without a certificate, so it cannot ask for one; and it
        // cannot pass for a program that has one.
        let own = try Signature.broker.get()
        precondition(own == nil)
        var passed = true
        do { try Signature.check(Signature.running(nil), "anchor apple generic") } catch { passed = false }
        precondition(!passed)
        print("Only a build without a certificate runs a broker without one.")
    }
}
