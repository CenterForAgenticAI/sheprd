// Reads the window of a second copy of this program as an agent would: labels and values are told,
// what a password field holds is not. Needs Accessibility and Screen
// Recording for the program that runs it, and shows the window for a moment
// behind the others. It takes neither focus nor the pointer.
import AppKit

enum Refusal: Error { case invalid(String), failed(String) }

let secret = "correct horse battery"

@main
struct ReadWindow {
    @MainActor
    static func main() async throws {
        if CommandLine.arguments.contains("show") { show() }
        let locked = (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool == true
        guard AXIsProcessTrusted(), CGPreflightScreenCaptureAccess(), !locked else {
            print("Skipped: unlock this Mac, and allow this program Accessibility and Screen Recording.")
            exit(2)
        }
        let child = Process()
        child.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
        child.arguments = ["show"]
        let output = Pipe()
        child.standardOutput = output
        try child.run()
        defer { child.terminate() }
        let line = String(decoding: output.fileHandleForReading.availableData, as: UTF8.self)
        guard let number = CGWindowID(line.trimmingCharacters(in: .newlines)) else { throw Refusal.failed("no window") }
        try await check(number, pid: child.processIdentifier)
    }

    /// The window to read, until the reader ends or thirty seconds have passed.
    @MainActor
    static func show() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let window = NSWindow(contentRect: NSRect(x: 40, y: 40, width: 360, height: 200),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.title = "Read me"
        let button = NSButton(title: "Save draft", target: nil, action: nil)
        button.isEnabled = false
        let name = NSTextField(string: "Ada")
        name.placeholderString = "Name"
        let password = NSSecureTextField(string: secret)
        password.placeholderString = "Password"
        let stack = NSStackView(views: [button, name, password])
        stack.orientation = .vertical
        window.contentView = stack
        window.orderBack(nil)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            print(window.windowNumber)
            fflush(stdout)
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 30) { exit(0) }
        app.run()
    }

    static func check(_ number: CGWindowID, pid: pid_t) async throws {
        // Not one an agent may name: this program has no bundle ID.
        precondition(!AppWindow.all().contains { $0.id == number })
        precondition((try? AppWindow.find(Int(number))) == nil)
        let rows = CGWindowListCopyWindowInfo([.optionIncludingWindow], number) as? [[String: Any]] ?? []
        guard let bounds = rows.first?[kCGWindowBounds as String] as? NSDictionary,
              let frame = CGRect(dictionaryRepresentation: bounds) else { throw Refusal.failed("no window") }
        let window = AppWindow(id: number, pid: pid, app: "Test", bundle: "test", title: "Read me",
                               frame: frame, onScreen: true)
        let read = try readWindow(window, filter: ElementFilter())
        let elements = read["elements"] as? [[String: Any]] ?? []
        func one(_ role: String, where matches: ([String: Any]) -> Bool) -> [String: Any]? {
            elements.first { $0["role"] as? String == role && matches($0) }
        }
        precondition(one("Button") { $0["label"] as? String == "Save draft" && $0["states"] as? [String] == ["disabled"] } != nil)
        precondition(one("TextField") { $0["value"] as? String == "Ada" } != nil)
        let hidden = one("TextField") { ($0["states"] as? [String])?.contains("password") == true }
        precondition(hidden != nil && hidden?["value"] == nil)
        let json = String(decoding: try JSONSerialization.data(withJSONObject: read), as: UTF8.self)
        precondition(!json.contains(secret))
        let found = try readWindow(window, filter: ElementFilter(role: "button", query: "SAVE"))
        precondition((found["elements"] as? [[String: Any]])?.count == 1)
        precondition(read["complete"] as? Bool == true)

        let picture = try await captureWindow(window, action: ["width": 640])
        precondition((picture["width"] as? Int ?? 0) > 0 && (picture["jpeg"] as? String)?.isEmpty == false)
        let started = Date()
        let apps = listApps()["apps"] as? [[String: Any]] ?? []
        print("Window read, password withheld, picture taken; \(apps.count) apps listed in \(Int(Date().timeIntervalSince(started) * 1000)) ms.")
    }
}
