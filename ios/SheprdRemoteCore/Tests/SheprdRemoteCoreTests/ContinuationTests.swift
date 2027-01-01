import Foundation
import SheprdRemoteCore
import Testing

struct ContinuationTests {
    @Test func completedResponsesAcrossSteers() throws {
        let entries = try JSONDecoder().decode([Entry].self, from: Data("""
        [
            {"id":1,"kind":{"type":"agent","text":"One"}},
            {"id":2,"kind":{"type":"user","text":"A steer"}},
            {"id":3,"kind":{"type":"turn","duration_ms":5,"end":"done","ended_ms":12}},
            {"id":4,"kind":{"type":"agent","text":"Partial"}},
            {"id":5,"kind":{"type":"turn","duration_ms":1,"end":"failed","ended_ms":14}},
            {"id":6,"kind":{"type":"agent","text":"Live"}}
        ]
        """.utf8))
        let steer = try #require(ResponsePoint.prompt(entries[1]))
        #expect(steer.id == 2)
        #expect(steer.isPrompt)
        #expect(ResponsePoint.prompt(entries[0]) == nil)
        var shared = entries[1]
        shared.guest = Guest(name: "Guest", tool: "share")
        #expect(ResponsePoint.prompt(shared) == nil)
        let points = ResponsePoint.points(entries)
        #expect(points[1]?.id == 3)
        #expect(points[3] == .response(id: 3, ended: 12))
        #expect(points.count == 2)
    }
}
