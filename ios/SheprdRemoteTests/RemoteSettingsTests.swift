import XCTest
@testable import SheprdRemote

final class RemoteSettingsTests: XCTestCase {
    private func fixture() throws -> HostSettings {
        try JSONDecoder().decode(HostSettings.self, from: Data("""
        {"platform":"Linux","revision":"a","fields":[
          {"key":"chat.glide","page":"Chat","group":"Layout","title":"Smooth chat scrolling","value":false,"options":[]},
          {"key":"chat.sleep_after","page":"Chat","group":"Agents","title":"Freeze idle agents after","value":30,
           "options":[{"value":30,"title":"30 min"}]},
          {"key":"theme","page":"Theme","group":"Appearance","title":"Theme","value":null,
           "options":[{"value":"Nord","title":"Nord"}]}
        ]}
        """.utf8))
    }

    func testSearchAndWireValues() throws {
        let response = try fixture()
        let fields = response.fields
        XCTAssertEqual(response.groups(page: "Chat", query: "").map(\.title), ["Layout", "Agents"])
        XCTAssertEqual(response.groups(page: nil, query: "idle").map(\.title), ["Chat · Agents"])
        XCTAssertEqual(fields[0].value, .toggle(false))
        XCTAssertTrue(fields[1].matches("IDLE"))
        XCTAssertFalse(fields[0].matches("Agents"))
        XCTAssertEqual(fields[1].label(fields[1].value), "30 min")
        XCTAssertEqual(fields[2].label(fields[2].value), "Custom")
        XCTAssertEqual(fields[2].options.first?.value, .name("Nord"))
        let edit = HostSettings.Edit(key: "chat.glide", value: .toggle(true), revision: "a")
        let data = try JSONEncoder().encode(edit)
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual(body["value"] as? Bool, true)
        XCTAssertEqual(body["revision"] as? String, "a")
    }

    @MainActor
    func testLateReadFromPreviousHostDoesNotPopulateNewPage() throws {
        let editor = HostSettingsEditor(device: "a")
        let ticket = try XCTUnwrap(editor.begin(nil))
        editor.select("b")
        editor.finish(ticket, result: .success(try fixture()))
        XCTAssertEqual(editor.device, "b")
        XCTAssertNil(editor.snapshot)
        XCTAssertFalse(editor.busy)
    }

    @MainActor
    func testPendingSaveConflictAndReload() throws {
        let editor = HostSettingsEditor(device: "a")
        let first = try fixture()
        editor.finish(try XCTUnwrap(editor.begin(nil)), result: .success(first))
        let edit = HostSettings.Edit(key: "chat.glide", value: .toggle(true), revision: "a")
        let ticket = try XCTUnwrap(editor.begin(edit))
        XCTAssertTrue(editor.busy)
        XCTAssertNil(editor.begin(edit))
        editor.select("b")
        XCTAssertEqual(editor.device, "a")
        editor.finish(ticket, result: .failure(RemoteError.status(409, "conflict")))
        XCTAssertFalse(editor.busy)
        XCTAssertTrue(editor.conflict)
        XCTAssertNotNil(editor.problem)
        XCTAssertEqual(editor.pending?.value, .toggle(true))
        XCTAssertNil(editor.begin(edit))
        editor.finish(try XCTUnwrap(editor.begin(nil)), result: .success(first))
        XCTAssertNil(editor.pending)
        XCTAssertNil(editor.problem)
        editor.finish(try XCTUnwrap(editor.begin(edit)), result: .success(first))
        XCTAssertTrue(editor.saved)
        XCTAssertNil(editor.pending)
    }
}
