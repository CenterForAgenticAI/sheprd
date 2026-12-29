import Foundation
import Testing
@testable import SheprdRemoteCore

/// The chat that looks for what a search missed, and what the phone tells it.
struct AgentFindTests {
    private let studio: Fingerprint
    private let link = "?on=ABABABABABABABAB"

    init() throws {
        studio = try #require(Fingerprint(String(repeating: "ab", count: 32)))
    }

    private func place(_ title: String = "Add analytics", screen: AgentFind.Place.Screen = .chat(pane: "wF9:p1")) -> AgentFind.Place {
        AgentFind.Place(title: title, space: "sheprd", computer: "studio", screen: screen, on: studio)
    }

    @Test func asksForTheSearchInAWorkspaceOfItsOwn() throws {
        let start = ChatStart(mode: "plan", option: "mode", autoAccept: false)
        let request = AgentFind.request(for: " analyrics\n2206 ", home: "/Users/me", agent: "claude", start: start, places: [place()])
        #expect(request.cwd == "/Users/me")
        #expect(request.separate == true)
        #expect(request.agent == "claude")
        #expect(request.start == start)
        #expect(request.title == "Find: analyrics 2206")
        #expect(request.prompt == "Find “analyrics 2206”. I searched Sheprd and nothing matched.")
        let object = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? [String: Any])
        #expect(object["find"] as? [String: String] == ["places": "- Add analytics · space sheprd · studio · sheprd://chat/wF9%3Ap1\(link)"])
        let other = try JSONSerialization.jsonObject(with: JSONEncoder().encode(NewWorkspaceRequest(cwd: "/a", agent: "codex"))) as? [String: Any]
        #expect(other?.keys.contains("find") == false)
    }

    @Test func cutsALongSearch() throws {
        let request = AgentFind.request(for: String(repeating: "x", count: 500), home: "/", agent: "a", start: nil, places: [])
        #expect(request.title == "Find: \(String(repeating: "x", count: 39))…")
        #expect(request.prompt.hasPrefix("Find “\(String(repeating: "x", count: 119))…”."))
    }

    @Test func findsNothingForABlankSearch() {
        #expect(AgentFind.canFind("a"))
        #expect(!AgentFind.canFind(""))
        #expect(!AgentFind.canFind(" \n\t"))
    }

    @Test func runsOnTheFilteredComputerThenTheLastThenTheFirst() {
        let connected = ["a", "b", "c"]
        #expect(AgentFind.computer(filteredTo: ["c"], last: "b", connected: connected) == "c")
        #expect(AgentFind.computer(filteredTo: ["a", "b", "c"], last: "b", connected: connected) == "b")
        #expect(AgentFind.computer(filteredTo: ["z"], last: "b", connected: connected) == "b")
        #expect(AgentFind.computer(filteredTo: [], last: "z", connected: connected) == "a")
        #expect(AgentFind.computer(filteredTo: ["a"], last: "a", connected: []) == nil)
    }

    @Test func writesEachFieldOnOneLine() {
        var full = place("Add\nanalytics\u{1b}")
        full.branch = "feat/analytics"
        full.pullRequest = 12
        full.pullRequestTitle = "Count\tvisits"
        full.status = .working
        #expect(full.line == "- Add analytics · space sheprd · branch feat/analytics · PR #12 Count visits · studio · working · sheprd://chat/wF9%3Ap1\(link)")
        full.pullRequestTitle = nil
        full.branch = " "
        full.status = .blocked
        full.screen = .term(pane: "core:t7")
        #expect(full.line == "- Add analytics · space sheprd · PR #12 · studio · needs you · sheprd://term/core%3At7\(link)")
        #expect(place("", screen: .workspace("w 1/2")).line == "- space sheprd · studio · sheprd://workspace/w%201%2F2\(link)")
    }

    @Test func boundsAFieldAndTheList() {
        let long = place(String(repeating: "é", count: 5000))
        #expect(long.line.hasPrefix("- \(String(repeating: "é", count: 119))… · space"))
        let many = AgentFind.list(Array(repeating: place(), count: 1000)).split(separator: "\n")
        #expect(many.count == AgentFind.maxLines)
        let text = AgentFind.list(Array(repeating: long, count: 1000))
        #expect(text.utf8.count <= AgentFind.maxBytes)
        #expect(text.utf8.count > AgentFind.maxBytes - 400)
        #expect(text.split(separator: "\n").allSatisfy { $0 == long.line })
    }

    /// What a line links to opens again where it says.
    @Test func linksReadBack() throws {
        for pane in ["wF9:p1", "core:0a1b2c3d-7437", "%12", "a/b c", "é"] {
            let start = try #require(place(screen: .chat(pane: pane)).line.split(separator: " ").last)
            let url = try #require(URL(string: String(start)))
            #expect(ScreenLink.screen(url) == .chat(pane: pane))
        }
    }
}

struct ListSearchTests {
    private func finds(_ query: String, _ names: [String?], pull: UInt64? = nil) -> Bool {
        ListSearch(query).matches(names, pullRequest: pull)
    }

    @Test func findsNamesInAnyCase() {
        #expect(finds("ANALYTICS", ["Add analytics", nil]))
        #expect(finds(" analytics ", [nil, "feat/analytics"]))
        #expect(!finds("analyrics", ["Add analytics", "main"]))
        #expect(finds(" ", []))
    }

    @Test func findsAPullRequestByItsNumber() {
        for query in ["2206", "#2206", "#22"] {
            #expect(finds(query, ["Fix"], pull: 2206), "\(query)")
        }
        #expect(finds("#2206", ["fix/2206-crash"]))
        #expect(finds("2206", ["fix/2206-crash"], pull: 9))
        #expect(!finds("2206", ["Fix"], pull: 12206))
        #expect(!finds("2206", ["Fix"]))
        #expect(!finds("#", ["Fix"], pull: 2206))
        #expect(!finds("#2206 a", ["Fix"], pull: 2206))
    }

    /// A chat's row can show a pull request other than its workspace's.
    @Test func findsAPullRequestItsUpdateNames() {
        func finds(_ query: String, _ text: String, kind: UpdateDigest.Kind = .pullRequests) -> Bool {
            ListSearch(query).matches(["Fix"], update: UpdateDigest(kind: kind, mark: .failed, text: text), pullRequest: 9)
        }
        for query in ["2837", "#2837", "#28", "9"] {
            #expect(finds(query, "#2837 · 2 of 15 checks failed"), "\(query)")
        }
        #expect(finds("#2841", "#2837, #2841 · Checks passed"))
        #expect(!finds("15", "#2837 · 2 of 15 checks failed"))
        #expect(!finds("837", "#2837 · 2 of 15 checks failed"))
        #expect(!finds("2837", "#2837", kind: .cpu))
    }
}
