import Foundation
import MoonKit
import XCTest
@testable import SheprdRemote

/// Agents' Luau components on the phone: the cases in
/// `design/components/fixtures`, which the desktop and Android replay too.
@MainActor
final class ChatComponentTests: XCTestCase {
    private static let names = ["merge", "kit", "nothing"]
    private var fixtures: URL {
        URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appending(path: "design/components/fixtures")
    }

    private func source(_ name: String) throws -> String {
        try String(contentsOf: fixtures.appending(path: "\(name).luau"), encoding: .utf8)
    }

    private func steps(_ name: String) throws -> [[String: Any]] {
        let data = try Data(contentsOf: fixtures.appending(path: "\(name).json"))
        return try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [[String: Any]])
    }

    /// The kit's own answers are the ones the fixtures hold.
    func testTheKitAnswersAsTheFixturesSay() throws {
        let kit = try XCTUnwrap(ChatComponent.dialect?.chunks.first)
        let plain = Dialect([kit, .init(name: "echo.luau", source: """
            local kit = ...
            local ui, mod, send = ui, mod, send
            return function()
                kit.init()
                local function show(effects)
                    return { effects = effects, view = kit.view() }
                end
                return mod {
                    init = function() return {}, { send "app:step" (show()) } end,
                    view = function() return ui.column {} end,
                    update = function(_, event) return nil, { send "app:step" (show(kit.update(event.msg))) } end,
                }
            end
            """)])
        for name in Self.names {
            let workspace = Workspace(program: try source(name), dialect: plain)
            var told: [LuauValue] = []
            workspace.answer = { _, message, _ in told.append(message); return true }
            workspace.reload()
            for (index, step) in try steps(name).enumerated() {
                if let send = step["send"] { workspace.send(.fields(["msg": value(send)]), to: Workspace.shell) }
                XCTAssertEqual(workspace.problems, [:], "\(name) \(index)")
                let answer = try XCTUnwrap(told.last, "\(name) \(index)")
                XCTAssertEqual(told.count, index + 1, name)
                XCTAssertEqual(answer["view"], step["view"].flatMap(present).map(value), "\(name) \(index)")
                XCTAssertEqual(answer["effects"]?.array ?? [], (step["effects"] as? [Any] ?? []).map(value), "\(name) \(index)")
            }
        }
    }

    /// And every one of them draws with elements MoonUI has.
    func testEveryFixtureDraws() throws {
        for name in Self.names {
            let workspace = Workspace(program: try source(name), dialect: try XCTUnwrap(ChatComponent.dialect))
            workspace.answer = { _, _, _ in true }
            workspace.reload()
            for (index, step) in try steps(name).enumerated() {
                if let send = step["send"] { workspace.send(.fields(["msg": value(send)]), to: Workspace.shell) }
                XCTAssertEqual(workspace.problems, [:], "\(name) \(index)")
                XCTAssertEqual(workspace.drawing(of: Workspace.shell).tree?.problems, [], "\(name) \(index)")
                XCTAssertEqual(workspace.warnings, [:], "\(name) \(index)")
            }
        }
    }

    func testATapPutsItsResultInTheMessageBox() throws {
        let components = ChatComponents()
        let component = components.component("md/1/0", source: try source("merge"))
        XCTAssertNil(component.problem)
        let workspace = try running(component)
        workspace.send(.fields(["id": .string("note"), "value": .string("after lunch")]), to: Workspace.shell)
        XCTAssertEqual(components.results, [])
        workspace.send(.fields(["msg": .string("go")]), to: Workspace.shell)
        XCTAssertEqual(components.takeResults(), ["""
            The component sent a result: "Merge #12"
            ```json
            {"how":"Merge","note":"after lunch","pull_requests":["#12"]}
            ```
            """])
        XCTAssertEqual(components.results, [])
        // The same row keeps its component, and its state.
        XCTAssertTrue(components.component("md/1/0", source: try source("merge")) === component)
    }

    func testATimerRunsButCannotSend() async throws {
        let components = ChatComponents()
        let component = components.component("a", source: """
            return herdr.mod {
              init = function() return { n = 0 } end,
              update = function(state, msg)
                if msg == "go" then return state, { herdr.timer(1, "tick"), herdr.timer(1, "tick") } end
                state.n += 1
                return state, { herdr.send("unasked") }
              end,
              view = function(state) return require("@herdr/ui").text("n" .. state.n) end,
            }
            """)
        let workspace = try running(component)
        workspace.send(.fields(["msg": .string("go")]), to: Workspace.shell)
        try await Task.sleep(for: .seconds(1.6))
        XCTAssertNil(component.problem)
        XCTAssertEqual(workspace.drawing(of: Workspace.shell).tree?.text, "n1")
        XCTAssertEqual(components.results, [])
    }

    func testWhatItMayNotDoSaysWhy() throws {
        let components = ChatComponents()
        let refused = [
            ("return herdr.mod {", "main.luau"),
            ("while true do end", "endless loop"),
            ("while true do pcall(function() while true do end end) end", "endless loop"),
            ("local t = {} for i = 1, 1e6 do t[i] = string.rep('x', 1000) .. i end", "memory"),
            ("return herdr.mod { view = function() return { type = 'screen' } end }", "view"),
            ("mod.list = nil", "nil"),
        ]
        for (index, (source, says)) in refused.enumerated() {
            let problem = components.component("\(index)", source: source).problem
            XCTAssertTrue(problem?.contains(says) == true, "\(source): \(problem ?? "nothing")")
        }
    }

    /// Luau reads nested source on the main thread's stack: it must refuse
    /// what is too deep before that runs out.
    func testDeeplyNestedSourceDoesNotCrash() {
        let components = ChatComponents()
        for (open, close) in [("(", ")"), ("{", "}"), ("(function() return ", " end)()"), ("-", ""), ("if a then b else ", ""),
                              ("f(", ")"), ("not ", ""), ("`{", "}`")] {
            for depth in [150, 900, 1100] {
                let source = "return " + String(repeating: open, count: depth) + "1" + String(repeating: close, count: depth)
                XCTAssertNotNil(components.component("\(open)\(depth)", source: source).problem, "\(open) \(depth)")
            }
        }
        for depth in [150, 900, 1100] {
            let source = String(repeating: "do ", count: depth) + String(repeating: " end", count: depth)
            XCTAssertNotNil(components.component("do\(depth)", source: source).problem)
        }
    }

    func testTheFirstShownMakesRoom() throws {
        let components = ChatComponents()
        let source = try source("nothing")
        let first = components.component("first", source: source)
        for index in 0..<ChatComponents.maxRunning { _ = components.component("\(index)", source: source) }
        guard case .paused = first.state else { return XCTFail("still running") }
        first.start()
        XCTAssertNoThrow(try running(first))
    }

    // MARK: Parts

    private func running(_ component: ChatComponent) throws -> Workspace {
        guard case let .running(workspace) = component.state else { throw XCTSkip("not running") }
        return workspace
    }

    private func present(_ json: Any) -> Any? { json is NSNull ? nil : json }

    /// JSON as Luau values, as the kit's answers come back.
    private func value(_ json: Any) -> LuauValue {
        switch json {
        case let number as NSNumber:
            CFGetTypeID(number) == CFBooleanGetTypeID() ? .bool(number.boolValue) : .number(number.doubleValue)
        case let text as String: .string(text)
        case let list as [Any]: .table(array: list.map(value), fields: [:])
        case let fields as [String: Any]: .fields(fields.mapValues(value))
        default: .emptyTable
        }
    }

}
