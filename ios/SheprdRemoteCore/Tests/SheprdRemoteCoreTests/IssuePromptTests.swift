import Foundation
import Testing
@testable import SheprdRemoteCore

@Suite struct IssuePromptTests {
    private static let url = URL(string: "https://github.com/sheprd-labs/sheprd/issues/7")

    private static func reserved(_ text: String) -> TextShortcut {
        TextShortcut(id: IssuePrompt.shortcutID, title: IssuePrompt.shortcutTitle, text: text)
    }

    @Test func rendersTheDefaultWithOnlyTheNumberRepositoryAndLink() {
        let render = { (url: URL?) in
            IssuePrompt.render(IssuePrompt.defaultTemplate, number: 7, repository: "sheprd-labs/sheprd", url: url)
        }
        #expect(render(Self.url) == "Work on GitHub issue #7 in sheprd-labs/sheprd.\nhttps://github.com/sheprd-labs/sheprd/issues/7")
        // No link, or one that is not https, leaves `{url}` empty and the
        // trailing newline trimmed.
        #expect(render(nil) == "Work on GitHub issue #7 in sheprd-labs/sheprd.")
        #expect(render(URL(string: "http://github.com/x/y/issues/7")) == "Work on GitHub issue #7 in sheprd-labs/sheprd.")
        #expect(render(URL(string: "javascript:alert(1)")) == "Work on GitHub issue #7 in sheprd-labs/sheprd.")
    }

    @Test func rendersEachPlaceholderOnceAndLeavesOthersAlone() {
        let rendered = IssuePrompt.render(
            "  \n{number}/{number} {repository} {title} {body} {url}{ {\n\n",
            number: 7, repository: "a/{url}", url: Self.url
        )
        // A value is never read as a placeholder, unknown ones stay as typed.
        #expect(rendered == "7/7 a/{url} {title} {body} https://github.com/sheprd-labs/sheprd/issues/7{ {")
    }

    @Test func theTemplateIsTheReservedShortcutOrTheDefault() {
        let list = TextShortcuts(bounding: [.proceed], updatedMs: 1)
        #expect(list.customIssuePrompt == nil)
        #expect(list.issuePromptTemplate == IssuePrompt.defaultTemplate)

        let custom = TextShortcuts(bounding: [.proceed, Self.reserved("Fix #{number}")], updatedMs: 2)
        #expect(custom.customIssuePrompt == "Fix #{number}")
        #expect(custom.issuePromptTemplate == "Fix #{number}")
        #expect(custom.visible == [.proceed])
    }

    @Test func settingTheTemplateUpsertsAndResettingRemovesIt() {
        let set = TextShortcuts.settingIssuePrompt("Fix #{number}", in: [.proceed])
        #expect(set == [.proceed, Self.reserved("Fix #{number}")])
        // A second edit replaces it in place.
        let edited = TextShortcuts.settingIssuePrompt("Do {url}", in: [Self.reserved("Fix #{number}"), .proceed])
        #expect(edited == [Self.reserved("Do {url}"), .proceed])
        // Reset, blank text, or the default text all fall back to the default.
        #expect(TextShortcuts.settingIssuePrompt(nil, in: set) == [.proceed])
        #expect(TextShortcuts.settingIssuePrompt(" \n", in: set) == [.proceed])
        #expect(TextShortcuts.settingIssuePrompt(IssuePrompt.defaultTemplate, in: set) == [.proceed])
        #expect(TextShortcuts.settingIssuePrompt(nil, in: [.proceed]) == [.proceed])
    }

    @Test func theReservedEntrySurvivesSyncBoundsAndJSON() throws {
        let list = TextShortcuts(bounding: [.proceed, Self.reserved("Fix #{number}")], updatedMs: 3)
        #expect(list.shortcuts.count == 2)
        let decoded = try JSONDecoder().decode(TextShortcuts.self, from: list.save())
        #expect(decoded.customIssuePrompt == "Fix #{number}")

        var sync = ShortcutSync(local: TextShortcuts(bounding: [.proceed], updatedMs: 1))
        _ = sync.edit(TextShortcuts.settingIssuePrompt("Fix #{number}", in: sync.local.shortcuts), now: 10)
        #expect(sync.local.customIssuePrompt == "Fix #{number}")
        #expect(sync.local.updatedMs == 10)
    }

    @Test func editingVisibleShortcutsKeepsTheReservedEntry() {
        let other = TextShortcut(id: "tests", title: "Tests", text: "Run the tests.")
        let all: [TextShortcut] = [.proceed, Self.reserved("Fix #{number}"), other]
        let visible = TextShortcuts.visible(all)
        #expect(visible == [.proceed, other])
        // Deleting and reordering work on what is shown; the template stays.
        #expect(TextShortcuts.keepingReserved([other], from: all) == [other, Self.reserved("Fix #{number}")])
        #expect(TextShortcuts.keepingReserved([], from: all) == [Self.reserved("Fix #{number}")])
        // A reserved entry in the edited list is never duplicated.
        #expect(TextShortcuts.keepingReserved(all, from: all) == [.proceed, other, Self.reserved("Fix #{number}")])
    }

    @Test func theReservedEntryIsNeverUsedOrPinned() {
        let all: [TextShortcut] = [.proceed, Self.reserved("Fix #{number}")]
        #expect(TextShortcuts.recordingUse(of: IssuePrompt.shortcutID, in: all) == nil)
        #expect(TextShortcuts.togglingPin(of: IssuePrompt.shortcutID, in: all) == nil)
        let used = TextShortcuts.recordingUse(of: TextShortcut.proceed.id, in: all, sort: .manual)
        #expect(used?.first { $0.id == TextShortcut.proceed.id }?.uses == 1)
        #expect(used?.first(where: \.isReserved)?.uses == 0)
    }
}
