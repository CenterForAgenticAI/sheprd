import MoonKit
import SheprdGitHub
import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

/// The Luau Issues screen: what `IssuesProvider` publishes to it, and the
/// bundled `ios/Luau/issues` drawing every state without problems.
@MainActor
final class LuauIssuesTests: XCTestCase {
    private let host = GitHubHost("github.com")!

    private func issue(
        _ number: UInt64,
        _ title: String,
        ago: TimeInterval,
        comments: Int = 0,
        assigned: Bool = false,
        created: Bool = false
    ) -> GitHubSearchIssue {
        GitHubSearchIssue(
            host: host, owner: "sheprd-labs", repo: "sheprd", number: number, title: title,
            state: .open, author: created ? "octocat" : "hubot",
            assignees: assigned ? ["octocat"] : [],
            labels: [GitHubIssueLabel(name: "ios", color: "0a84ff")],
            commentCount: comments, updatedAt: .now.addingTimeInterval(-ago),
            isAssignedToMe: assigned, isCreatedByMe: created
        )
    }

    private var lists: IssueLists {
        IssueLists(
            items: [
                issue(1408, "Add GitHub issues tab", ago: 60, comments: 4, assigned: true, created: true),
                issue(1402, "Search field loses focus", ago: 180, comments: 9, assigned: false, created: false),
                issue(1389, "Surface VM reservation owner", ago: 3600, comments: 1, assigned: false, created: true),
            ],
            total: 12
        )
    }

    private var computers: [ComputerWorkspaces] {
        let json = #"{"id":"w1","label":"1408","cwd":"/code/sheprd","chats":[],"terminals":[],"github":{"host":"github.com","owner":"sheprd-labs","repo":"sheprd","branch":"1408-add-github-issues-tab"}}"#
        let workspace = try? JSONDecoder().decode(Home.Workspace.self, from: Data(json.utf8))
        return [ComputerWorkspaces(device: "d1", computer: "MacBook Pro", workspaces: [workspace].compactMap { $0 })]
    }

    private func snapshot(
        _ lists: GitHubDirect.IssueListsState,
        query: String = "",
        sort: IssueSort = .updated,
        filter: IssueFilter = IssueFilter()
    ) -> IssuesSnapshot {
        IssuesSnapshot(
            lists: lists, loading: false, refreshing: false, query: query,
            sort: sort, filter: filter, device: "iPhone", computers: computers
        )
    }

    private func ids(_ value: LuauValue) -> [String] {
        value["items"]?.array?.compactMap(\.string) ?? []
    }

    func testPublishesMostRecentFirstFilteredAndPlaced() throws {
        let read = snapshot(.read(lists))
        XCTAssertEqual(read.value["status"]?.string, "read")
        XCTAssertEqual(read.value["sectionTitle"]?.string, "Recent")
        XCTAssertEqual(ids(read.value), [lists.items[0].id, lists.items[1].id, lists.items[2].id])
        XCTAssertEqual(read.value["total"]?.number, 12)

        let first = try XCTUnwrap(read.value["rows"]?[lists.items[0].id])
        XCTAssertEqual(first["repository"]?.string, "sheprd-labs/sheprd #1408")
        XCTAssertEqual(first["places"]?.array, [.fields(["computer": .string("MacBook Pro"), "device": .string("d1"), "workspace": .string("w1")])])

        let assignedOnly = snapshot(.read(lists), filter: IssueFilter(scope: .assigned))
        XCTAssertEqual(assignedOnly.value["sectionTitle"]?.string, "Assigned to me")
        XCTAssertEqual(ids(assignedOnly.value), [lists.items[0].id])

        let createdOnly = snapshot(.read(lists), filter: IssueFilter(scope: .created))
        XCTAssertEqual(createdOnly.value["sectionTitle"]?.string, "Created by me")
        XCTAssertEqual(ids(createdOnly.value), [lists.items[0].id, lists.items[2].id])

        let byComments = snapshot(.read(lists), sort: .comments)
        XCTAssertEqual(ids(byComments.value).first, lists.items[1].id)

        let searched = snapshot(.read(lists), query: "reservation")
        XCTAssertEqual(ids(searched.value), [lists.items[2].id])
    }

    func testBundledLuauDrawsEveryState() throws {
        let folder = try XCTUnwrap(Bundle.main.url(forResource: "Luau/issues", withExtension: nil))
        let states: [(GitHubDirect.IssueListsState, IssueFilter)] = [
            (.unread, IssueFilter()),
            (.noAccount, IssueFilter()),
            (.noAccount, IssueFilter(scope: .assigned)),
            (.failed(last: nil), IssueFilter()),
            (.failed(last: nil), IssueFilter(scope: .created)),
            (.failed(last: lists), IssueFilter()),
            (.read(IssueLists()), IssueFilter()),
            (.read(lists), IssueFilter()),
            (.read(lists), IssueFilter(scope: .assigned)),
            (.read(lists), IssueFilter(repository: "other/repo")),
        ]
        for (state, filter) in states {
            let workspace = Workspace(folders: Folders(builtin: folder))
            let published = snapshot(state, filter: filter)
            workspace.attach(FixedIssues(value: published.value))
            workspace.reload()
            XCTAssertEqual(workspace.problems, [:], "\(state) \(filter)")
            let tree = try XCTUnwrap(workspace.drawing(of: Workspace.shell).tree, "\(state)")
            XCTAssertEqual(tree.problems, [], "\(state)")
            XCTAssertEqual(tree.kind, .list)
            let expectedIDs = ids(published.value)
            let sections = tree.children.filter { $0.kind == .section && $0.lazyRows != nil }
            XCTAssertEqual(sections.count, expectedIDs.isEmpty ? 0 : 1, "\(state) \(filter)")
            if let section = sections.first {
                let rows = try XCTUnwrap(section.lazyRows)
                XCTAssertEqual(rows.count, expectedIDs.count)
                for (index, id) in expectedIDs.enumerated() {
                    let row = workspace.part(rows.function, key: .number(Double(index + 1)), of: Workspace.shell)
                    XCTAssertEqual(row.problems, [], "\(id)")
                    XCTAssertEqual(row.kind, .link)
                    XCTAssertEqual(row.props["route"]?["issue"]?.string, id)
                }
            }
        }
    }
}

@MainActor
private final class FixedIssues: Provider {
    let name = "issues"
    let value: LuauValue

    init(value: LuauValue) { self.value = value }

    func start(_ link: ProviderLink) { link.publish(value) }
}
