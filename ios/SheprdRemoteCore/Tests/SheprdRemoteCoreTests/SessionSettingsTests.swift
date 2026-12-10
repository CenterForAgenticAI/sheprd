import Foundation
import Testing
@testable import SheprdRemoteCore

/// Which control of the Session sheet each of a chat's settings gets.
@Suite struct SessionSettingsTests {
    private func transcript(modes: Bool = false, options: [String] = []) throws -> Transcript {
        var transcript = Transcript(agent: "gemini")
        if modes {
            transcript.modes = try JSONDecoder().decode(Modes.self, from: Data(
                #"{"available":[{"id":"default","name":"Default","description":"Asks first."},{"id":"plan","name":"Plan"}],"current":"default"}"#.utf8))
        }
        transcript.options = try options.map { try JSONDecoder().decode(ConfigOption.self, from: Data($0.utf8)) }
        return transcript
    }

    private func select(_ id: String, _ category: String, _ choices: String...) -> String {
        let listed = choices.map { #"{"id":"\#($0)","name":"\#($0)"}"# }.joined(separator: ",")
        return #"{"id":"\#(id)","name":"\#(id)","category":"\#(category)","kind":{"type":"select","choices":[\#(listed)],"current":"\#(choices[0])"}}"#
    }

    @Test func aModeSettingReplacesOlderModesSoModeShowsOnce() throws {
        let settings = SessionSettings(try transcript(
            modes: true, options: [select("mode", "mode", "ask", "auto"), select("model", "model", "neon", "carbon")]))
        #expect(settings.mode?.choices.map(\.id) == ["ask", "auto"])
        #expect(settings.mode?.command("auto") == .setOption(id: "mode", value: .choice("auto")))
        #expect(settings.others.map(\.id) == ["model"])
    }

    @Test func olderModesShowWhenTheAgentHasNoModeSetting() throws {
        let mode = try #require(SessionSettings(try transcript(modes: true)).mode)
        #expect(mode.name == "Mode")
        #expect(mode.picked?.description == "Asks first.")
        #expect(mode.command("plan") == .setMode("plan"))
    }

    @Test func theThinkingLevelLeavesTheOthersForItsOwnPicker() throws {
        let settings = SessionSettings(try transcript(
            options: [select("model", "model", "neon"), select("effort", "thought_level", "low", "high")]))
        #expect(settings.mode == nil)
        #expect(settings.thinking?.option == "effort")
        #expect(settings.others.map(\.id) == ["model"])
    }

    @Test func aSingleThinkingLevelStaysWithTheOthers() throws {
        let settings = SessionSettings(try transcript(options: [select("effort", "thought_level", "high")]))
        #expect(settings.thinking == nil)
        #expect(settings.others.map(\.id) == ["effort"])
    }
}
