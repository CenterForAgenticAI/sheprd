import Foundation
import Testing
@testable import SheprdRemoteCore

/// A computer's busy peaks, as the daemon's Rust tests write them.
struct LoadHistoryTests {
    @Test func decodesTheDaemonsAnswer() throws {
        let history = try JSONDecoder().decode(LoadHistory.self, from: WireTests.fixture("load_history"))
        #expect(history.stepMinutes == 30)
        #expect(history.cpu.count == 48)
        #expect(history.cpu.suffix(4) == [20, nil, 85, 30])
        #expect(history.memory.suffix(4) == [55, nil, 60, 62])
        #expect(LoadHistory.peak(history.cpu) == 85)
        #expect(history.start == Date(timeIntervalSince1970: TimeInterval(history.endMs) / 1000 - 24 * 3600))
        #expect(history.stepText == "A bar per 30 minutes")
    }

    @Test func namesEachStep() {
        func text(_ minutes: Int) -> String {
            LoadHistory(stepMinutes: minutes, endMs: 0, cpu: [], memory: []).stepText
        }
        #expect(text(60) == "A bar per hour")
        #expect(text(240) == "A bar per 4 hours")
        #expect(text(1440) == "A bar per day")
        #expect(text(2880) == "A bar per 2 days")
        #expect(LoadHistory.peak([nil, nil]) == nil)
    }

    @Test func theDemoFitsEachRangeWithAGap() throws {
        for range in LoadHistory.Range.allCases {
            let history = try #require(DemoData.loadHistory(of: DemoData.studio.device, range: range))
            #expect(history.cpu.count <= 48)
            #expect(history.cpu.count == history.memory.count)
            #expect(history.cpu.contains(nil))
            #expect(history.cpu.compactMap(\.self).allSatisfy { (0...100).contains($0) })
            #expect(history.memory.compactMap(\.self).allSatisfy { (0...100).contains($0) })
        }
        #expect(DemoData.loadHistory(of: "elsewhere", range: .day) == nil)
    }
}
