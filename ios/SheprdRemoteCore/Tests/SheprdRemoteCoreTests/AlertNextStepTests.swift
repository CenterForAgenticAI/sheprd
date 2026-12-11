import CryptoKit
import Foundation
import Testing
@testable import SheprdRemoteCore

/// A finished turn's suggested next message (`next`): shown under the
/// text, offered as Send next step beside Reply, and sent as a prompt.
@Suite struct AlertNextStepTests {
    static func finished(
        next: String?, more: [String]? = nil, pr: String? = nil, kind: String = "turn_ended", body: String = "Fixed it."
    ) throws -> SealedAlert {
        var json: [String: Any] = ["kind": kind, "computer": "AB", "pane": "p", "title": "Claude finished", "body": body]
        json["next"] = next
        json["more"] = more
        json["pr"] = pr
        return try JSONDecoder().decode(SealedAlert.self, from: JSONSerialization.data(withJSONObject: json))
    }

    @Test func aFinishedTurnWithOneOffersSendNextStepFirst() throws {
        let alert = try Self.finished(next: "Commit and open a PR")
        #expect(alert.nextStep == "Commit and open a PR")
        #expect(alert.presentation.category == AlertPresentation.nextStepCategory)
        #expect(alert.presentation.actions.map(\.id) == [AlertPresentation.sendNextAction, "reply"])
        #expect(alert.presentation.actions.map(\.title) == ["Send next step", "Reply"])
        // It sends a prompt, as Reply does: never from a locked phone unasked.
        #expect(alert.presentation.actions[0].style == .authenticated)
        #expect(alert.presentation.actions.allSatisfy { $0.icon != nil })
    }

    @Test func withAPullRequestTooItGetsItsOwnCategory() throws {
        let presentation = try Self.finished(next: "Merge it", pr: "https://github.com/o/r/pull/7").presentation
        #expect(presentation.category == "finished.next.pr.7")
        #expect(presentation.actions.map(\.id) == [AlertPresentation.sendNextAction, "reply", AlertPresentation.openPullRequestAction])
        // Not the plain pull request family, which offers no next step.
        #expect(presentation.category?.hasPrefix(AlertPresentation.pullRequestCategoryPrefix) == false)
    }

    @Test func theBodyEndsWithTheSuggestion() throws {
        #expect(try Self.finished(next: "Commit and open a PR").shownBody == "Fixed it.\nNext: Commit and open a PR")
        #expect(try Self.finished(next: "Run it", body: "").shownBody == "Next: Run it")
        #expect(try Self.finished(next: nil).shownBody == "Fixed it.")
    }

    @Test func anEmptyTooLongOrMisplacedOneIsNoSuggestion() throws {
        for next in [nil, "", "  ", String(repeating: "x", count: 201)] {
            let alert = try Self.finished(next: next)
            #expect(alert.nextStep == nil)
            #expect(alert.presentation == AlertPresentation.finished)
            #expect(alert.shownBody == "Fixed it.")
        }
        // Only a finished turn offers one.
        let question = try Self.finished(next: "Run it", kind: "question")
        #expect(question.nextStep == nil)
        #expect(try Self.finished(next: "Run it", kind: "error").presentation.actions.isEmpty)
    }

    @Test func sendNextStepSendsTheSuggestionAsAPrompt() {
        let command = AlertPresentation.command(action: AlertPresentation.sendNextAction, permission: nil, text: nil, next: " Commit and open a PR ")
        #expect(command == .prompt(text: "Commit and open a PR"))
        #expect(AlertPresentation.command(action: AlertPresentation.sendNextAction, permission: nil, text: nil, next: nil) == nil)
        // Reply still sends what was typed, not the suggestion.
        #expect(AlertPresentation.command(action: "reply", permission: nil, text: "No", next: "Commit") == .prompt(text: "No"))
    }

    @Test func moreSuggestionsFollowTheMainOneCheckedAndDeduplicated() throws {
        let alert = try Self.finished(next: "Commit", more: [" Run it again ", "", "Commit", String(repeating: "x", count: 201), "Port it", "Too many"])
        #expect(alert.nextSteps == ["Commit", "Run it again", "Port it"])
        #expect(alert.nextStep == "Commit")
        // Without a main one, the others are not offered.
        #expect(try Self.finished(next: nil, more: ["Run it"]).nextSteps.isEmpty)
        #expect(try Self.finished(next: "Run it", more: ["Commit"], kind: "question").nextSteps.isEmpty)
    }

    @Test func severalSuggestionsAreActionsTitledByTheirText() throws {
        let alert = try Self.finished(next: "Commit", more: ["Run it again", "Port it"])
        let presentation = alert.presentation
        #expect(presentation.actions.map(\.id) == [AlertPresentation.sendNextAction, "send-next:0", "send-next:1", "reply"])
        #expect(presentation.actions.map(\.title) == ["Commit", "Run it again", "Port it", "Reply"])
        #expect(presentation.actions.prefix(3).allSatisfy { $0.style == .authenticated })
        let category = try #require(presentation.category)
        #expect(category.hasPrefix(AlertPresentation.nextStepsCategoryPrefix))
        // Each set of suggestions, and pull request, has its own category.
        #expect(try Self.finished(next: "Commit", more: ["Port it"]).presentation.category != category)
        let withPull = try Self.finished(next: "Commit", more: ["Run it again", "Port it"], pr: "https://github.com/o/r/pull/7").presentation
        #expect(withPull.category != category)
        // iOS shows four actions at most: the last suggestion gives way to Open PR.
        #expect(withPull.actions.map(\.id) == [
            AlertPresentation.sendNextAction, "send-next:0", "reply", AlertPresentation.openPullRequestAction,
        ])
        #expect(withPull.actions.count <= AlertPresentation.maxAnswers)
        #expect(alert.shownBody == "Fixed it.\nNext: Commit\nNext: Run it again\nNext: Port it")
    }

    @Test func aSingleSuggestionLooksAsBefore() throws {
        let alert = try Self.finished(next: "Commit", more: [])
        #expect(alert.presentation.category == AlertPresentation.nextStepCategory)
        #expect(alert.presentation.actions.map(\.title) == ["Send next step", "Reply"])
        // A duplicate of the main one leaves just it.
        #expect(try Self.finished(next: "Commit", more: ["Commit"]).presentation == alert.presentation)
    }

    @Test func eachSendSendsItsOwnSuggestion() {
        let more = ["Run it again", "Port it"]
        func sent(_ action: String) -> ChatCommand? {
            AlertPresentation.command(action: action, permission: nil, text: nil, next: "Commit", more: more)
        }
        #expect(sent(AlertPresentation.sendNextAction) == .prompt(text: "Commit"))
        #expect(sent("send-next:0") == .prompt(text: "Run it again"))
        #expect(sent("send-next:1") == .prompt(text: "Port it"))
        #expect(sent("send-next:2") == nil)
        #expect(sent("send-next:x") == nil)
    }

    /// `Fixtures/notify/finished-next.json`, written by the computer's
    /// `apns` tests, opens to its suggestion.
    @Test func theDaemonsFinishedNextStepOpens() throws {
        let url = try #require(Bundle.module.url(forResource: "Fixtures/notify/finished-next", withExtension: "json"))
        let data = try Data(contentsOf: url)
        let fixture = try JSONDecoder().decode(SealedAlertFixtureTests.Fixture.self, from: data)
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: #require(Base64URL.decode(fixture.device_private_key)))
        let alert = try SealedAlert.open(fixture.apns.sealed, device: key.publicKey) { try key.sharedSecretFromKeyAgreement(with: $0) }
        let raw = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let plaintext = try #require(raw["plaintext"] as? [String: Any])
        #expect(alert.kind == .turnEnded)
        #expect(alert.next == plaintext["next"] as? String)
        #expect(alert.nextStep == "Commit and open a PR")
        #expect(alert.presentation.actions.first?.title == "Send next step")
        #expect(!alert.body.contains("::next"))
        #expect(alert.shownBody.hasSuffix("\nNext: Commit and open a PR"))
    }

    /// `Fixtures/notify/finished-nexts.json`, written by the computer's
    /// `apns` tests, opens to its three suggestions, the main one first.
    @Test func theDaemonsFinishedNextStepsOpen() throws {
        let url = try #require(Bundle.module.url(forResource: "Fixtures/notify/finished-nexts", withExtension: "json"))
        let data = try Data(contentsOf: url)
        let fixture = try JSONDecoder().decode(SealedAlertFixtureTests.Fixture.self, from: data)
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: #require(Base64URL.decode(fixture.device_private_key)))
        let alert = try SealedAlert.open(fixture.apns.sealed, device: key.publicKey) { try key.sharedSecretFromKeyAgreement(with: $0) }
        let raw = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let plaintext = try #require(raw["plaintext"] as? [String: Any])
        #expect(alert.more == plaintext["more"] as? [String])
        #expect(alert.nextSteps == ["Commit and open a PR", "Run it 50 times to confirm", "Apply the fix to iOS too"])
        #expect(alert.presentation.actions.map(\.title) == alert.nextSteps + ["Reply"])
        #expect(alert.shownBody.hasSuffix("\nNext: Commit and open a PR\nNext: Run it 50 times to confirm\nNext: Apply the fix to iOS too"))
    }
}
