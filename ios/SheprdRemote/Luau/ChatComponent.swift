import Foundation
import MoonKit
import Observation
import SheprdRemoteCore
import UIKit

/// A chat's Luau components: what its agent shows with `show`, each a
/// `herdr.mod { init, update, view }` run in a sandbox of its own and drawn
/// with MoonUI. The desktop runs the same source
/// (`crates/sheprd-gpui/src/chat/widgets/luau.rs`).
///
/// A component is the agent's, so it is untrusted: it sees nothing of the
/// app, has no files or network, and only a tap lets it put a result in the
/// message box, for the person to send.
@MainActor
@Observable
final class ChatComponents {
    /// Components running at once; the one shown longest ago makes room.
    static let maxRunning = 16

    /// What components sent, as text, until the composer takes it.
    private(set) var results: [String] = []
    @ObservationIgnored private var components: [String: ChatComponent] = [:]
    /// Row ids, the one shown last at the end.
    @ObservationIgnored private var shown: [String] = []

    nonisolated init() {}

    /// The component the row `id` shows, started first when `source` is new
    /// there. `settling` waits for a pause in a message still being written.
    func component(_ id: String, source: String, settling: Bool = false) -> ChatComponent {
        shown.removeAll { $0 == id }
        shown.append(id)
        if let component = components[id], component.source == source { return component }
        let component = ChatComponent(source: source) { [weak self] in self?.results.append($0) }
        components[id]?.pause()
        components[id] = component
        if settling { component.startSoon() } else { component.start() }
        makeRoom()
        return component
    }

    /// Gives up the results waiting, to put in the message box.
    func takeResults() -> [String] {
        defer { results = [] }
        return results
    }

    private func makeRoom() {
        let running = shown.compactMap { components[$0] }.filter(\.holdsPlace)
        for component in running.dropLast(Self.maxRunning) { component.pause() }
    }
}

/// One component of a chat.
@MainActor
@Observable
final class ChatComponent {
    enum State {
        /// Before its first view.
        case starting
        case running(Workspace)
        /// Unloaded to make room for others; it runs again from the start.
        case paused
    }

    let source: String
    private(set) var state = State.starting
    /// The person asked for its source rather than its view.
    var showsCode = false

    @ObservationIgnored private let sent: (String) -> Void
    /// The wait to start, then the one timer it may have.
    @ObservationIgnored private var waiting: Task<Void, Never>?
    /// A timer is calling it, not a tap.
    @ObservationIgnored private var untouched = false
    /// Opens a page a tap asked for.
    @ObservationIgnored var open: (URL) -> Void = { _ in }

    init(source: String, sent: @escaping (String) -> Void) {
        self.source = source
        self.sent = sent
    }

    isolated deinit { waiting?.cancel() }

    fileprivate var holdsPlace: Bool {
        if case .paused = state { false } else { true }
    }

    /// Why it does not draw, for a person and the agent to read.
    var problem: String? {
        guard case let .running(workspace) = state else { return nil }
        return workspace.problem(of: Workspace.shell)?.message ?? workspace.problems["messages"]?.message
    }

    /// Runs it from the start.
    func start() {
        waiting?.cancel()
        waiting = nil
        guard let dialect = Self.dialect else {
            state = .paused
            return
        }
        let workspace = Workspace(program: source, style: Self.style, dialect: dialect, limits: Self.limits)
        workspace.answer = { [weak self] what, message, _ in self?.answer(what, message) ?? false }
        untouched = true
        workspace.reload()
        untouched = false
        state = .running(workspace)
    }

    /// Starts it once its message has stopped growing for a moment.
    fileprivate func startSoon() {
        waiting = Task { [weak self] in
            guard (try? await Task.sleep(for: .milliseconds(500))) != nil else { return }
            self?.start()
        }
    }

    fileprivate func pause() {
        waiting?.cancel()
        waiting = nil
        state = .paused
    }

    private func answer(_ what: String, _ message: LuauValue) -> Bool {
        switch what {
        case "send":
            // Only a tap sends, so a timer cannot fill the message box.
            if !untouched {
                sent(ComponentFence.sent(summary: message["summary"]?.string ?? "", json: message["data"].flatMap(Self.json)))
            }
        case "timer":
            guard waiting == nil, let after = message["after"]?.number, after.isFinite else { break }
            let msg = message["msg"]
            waiting = Task { [weak self] in
                guard (try? await Task.sleep(for: .seconds(min(max(after, 1), 86_400)))) != nil else { return }
                self?.timerFired(msg)
            }
        case "open":
            guard !untouched, let text = message["url"]?.string, text.utf8.count <= 2048,
                  let url = URL(string: text), url.scheme?.lowercased() == "https", url.host() != nil
            else { break }
            open(url)
        default:
            return false
        }
        return true
    }

    private func timerFired(_ msg: LuauValue?) {
        waiting = nil
        guard case let .running(workspace) = state else { return }
        untouched = true
        defer { untouched = false }
        var event: [String: LuauValue] = [:]
        event["msg"] = msg
        workspace.send(.fields(event), to: Workspace.shell)
    }

    // MARK: What every component runs with

    /// Tighter than the app's own screens, as the desktop holds these
    /// tighter than mods a person installed.
    private static var limits: Limits {
        var limits = Limits()
        limits.budget = 400_000
        // It runs on the main thread.
        limits.seconds = 1
        limits.memory = 4 * 1024 * 1024
        return limits
    }

    /// `design/components/kit.luau`, which gives a component `herdr` and
    /// `@herdr/ui` and checks what it draws, then the part that draws it
    /// with MoonUI.
    static let dialect: Dialect? = {
        guard let kit = chunk("kit"), let moonui = chunk("Luau/chat/moonui") else { return nil }
        return Dialect([kit, moonui])
    }()

    private static func chunk(_ name: String) -> Dialect.Chunk? {
        Bundle.main.url(forResource: name, withExtension: "luau")
            .flatMap { try? String(contentsOf: $0, encoding: .utf8) }
            .map { Dialect.Chunk(name: "\(name).luau", source: $0) }
    }

    /// The tones a component colors with, from the app's tokens.
    private static let style: String = {
        let tones: [(String, UIColor)] = [
            ("accent", .tintColor),
            ("success", UIColor(Tokens.ToneInk.ready)),
            ("warning", UIColor(Tokens.ToneInk.waiting)),
            ("danger", UIColor(Tokens.ToneInk.attention)),
            ("attention", UIColor(Tokens.ToneInk.held)),
        ]
        let colors = tones.map { name, color in
            "\(name) = { light = \"\(hex(color, .light))\", dark = \"\(hex(color, .dark))\" }"
        }
        return "return { colors = { \(colors.joined(separator: ", ")) } }"
    }()

    private static func hex(_ color: UIColor, _ appearance: UIUserInterfaceStyle) -> String {
        var (red, green, blue, alpha) = (CGFloat.zero, CGFloat.zero, CGFloat.zero, CGFloat.zero)
        color.resolvedColor(with: UITraitCollection(userInterfaceStyle: appearance))
            .getRed(&red, green: &green, blue: &blue, alpha: &alpha)
        let byte = { (part: CGFloat) in Int((min(max(part, 0), 1) * 255).rounded()) }
        return String(format: "#%02X%02X%02X", byte(red), byte(green), byte(blue))
    }

    /// A result's data as JSON, its keys in order.
    private static func json(_ value: LuauValue) -> String? {
        func object(_ value: LuauValue) -> Any {
            switch value {
            case let .bool(on): on
            case let .number(number): LuauValue.integer(number).map { $0 as Any } ?? (number.isFinite ? number : NSNull())
            case let .string(text): text
            case let .table(array, fields): fields.isEmpty ? array.map(object) : fields.mapValues(object)
            }
        }
        return (try? JSONSerialization.data(
            withJSONObject: object(value), options: [.fragmentsAllowed, .sortedKeys, .withoutEscapingSlashes]
        )).map { String(decoding: $0, as: UTF8.self) }
    }
}
