import Foundation
import Testing
@testable import SheprdRemoteCore

/// Which chats list under the chat whose agent runs them, and what they say.
struct AgentNestingTests {
    private func chat(_ pane: String, creator: String? = nil, managed: Bool = true) -> Home.ChatRow {
        var chat = Home.ChatRow(pane: pane, tab: pane, title: pane, agent: "Claude", status: .idle)
        chat.labelTarget = "target-\(pane)"
        chat.creator = creator.map { "target-\($0)" }
        chat.managed = creator != nil && managed ? true : nil
        return chat
    }

    @Test func activityUsesDirectLinksEvenWhenHomeListsWorkersSeparately() {
        var worker = chat("worker", creator: "lead", managed: false)
        worker.status = .working
        worker.favorite = true
        var legacy = chat("legacy")
        legacy.coordinator = "target-lead"
        var grandchild = chat("nested", creator: "worker")
        grandchild.coordinator = "target-lead"
        var asking = chat("question", creator: "lead")
        asking.status = .blocked
        func space(_ id: String, _ chats: [Home.ChatRow]) -> Home.Workspace {
            Home.Workspace(id: id, label: id, branch: nil, cwd: "/", worktree: nil, session: nil,
                           pullRequest: nil, chats: chats, terminals: [])
        }
        let home = RepositoriesTests.home([
            space("main", [chat("lead"), legacy, grandchild]), space("other", [worker, asking, chat("unrelated")]),
        ])
        let workers = home.workers(of: "lead")
        #expect(workers == [asking, worker, legacy])
        #expect(workers.filter(\.workerRunning) == [worker])
        #expect(home.workers(of: "worker") == [grandchild])
        #expect(home.workers(of: "missing").isEmpty)
    }

    @Test func workersListUnderTheChatThatBeganItAll() {
        let rows = [chat("review", creator: "lead"), chat("lead"), chat("helper", creator: "review")]
        #expect(AgentNesting.callers(of: rows) == ["review": "lead", "helper": "lead"])
    }

    @Test func aChatThePersonPromptedOrWhoseCallerIsGoneKeepsItsRow() {
        #expect(AgentNesting.callers(of: [chat("lead"), chat("mine", creator: "lead", managed: false)]).isEmpty)
        #expect(AgentNesting.callers(of: [chat("orphan", creator: "closed")]).isEmpty)
    }

    @Test func aStarredWorkerKeepsItsRowAndItsOwnWorkers() {
        var starred = chat("review", creator: "lead")
        starred.favorite = true
        #expect(AgentNesting.callers(of: [chat("lead"), starred, chat("helper", creator: "review")]) == ["helper": "review"])
    }

    @Test func chatsNamingEachOtherAllShow() {
        #expect(AgentNesting.callers(of: [chat("a", creator: "b"), chat("b", creator: "a")]).isEmpty)
    }

    @Test func managedComesFromTheComputerAndOlderOnesLeaveItOut() throws {
        func decode(_ extra: String) throws -> Home.ChatRow {
            try JSONDecoder().decode(Home.ChatRow.self, from: Data(#"{"pane":"p","tab":"t","title":"T","status":"idle"\#(extra)}"#.utf8))
        }
        #expect(try decode(#","managed":true"#).managed == true)
        #expect(try decode("").managed == nil)
    }

    @Test func aWorkersLineIsShort() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        var worker = chat("w", creator: "lead")
        #expect(ChatStatusLine.of(worker, lastAnswer: now.addingTimeInterval(-60)).worker.text(at: now) == "Reported 1m ago")
        #expect(ChatStatusLine.of(worker).worker.text(at: now) == "Idle")
        worker.unread = true
        #expect(ChatStatusLine.of(worker, lastAnswer: now).worker.glyph == .reported)
        worker.status = .blocked
        #expect(ChatStatusLine.of(worker).worker.words == "Needs you")
        #expect(ChatStatusLine.waiting(on: 1).words == "Waiting on 1 agent")
    }
}
