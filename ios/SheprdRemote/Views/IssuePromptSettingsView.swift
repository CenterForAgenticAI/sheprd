import SheprdRemoteCore
import SwiftUI

/// Settings > Chats > Issue Worktree: the template a worktree made for a
/// GitHub issue fills its first prompt with (`IssuePrompt`). It is kept in
/// the synced text shortcuts as a reserved entry, so every paired computer,
/// Sheprd on the desktop, and the person's other devices share it. Saved
/// when the field loses focus or the page closes.
struct IssuePromptSettingsView: View {
    @Environment(AppModel.self) private var model
    @State private var draft = ""
    @State private var loaded = false
    @FocusState private var editing: Bool

    var body: some View {
        let store = model.shortcuts
        let length = draft.unicodeScalars.count
        List {
            Section {
                TextField("First prompt", text: $draft, axis: .vertical)
                    .lineLimit(3...10)
                    .autocorrectionDisabled()
                    .focused($editing)
                    .accessibilityIdentifier("issue-prompt-template")
            } header: {
                Text("Issue Worktree")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Fills the first prompt when you create a worktree from a GitHub issue; you can still change it there. Your computers keep the same template, so Sheprd and your other devices share it.")
                    if store.isFull, store.customIssuePrompt == nil {
                        // The template takes a place in the shortcut list.
                        Text("Delete a text shortcut to keep your own template: computers keep at most \(TextShortcuts.maxCount) shortcuts, this one included.")
                            .foregroundStyle(.red)
                    }
                    if length > TextShortcut.maxText * 9 / 10 {
                        Text("\(length) of \(TextShortcut.maxText) characters")
                            .foregroundStyle(length > TextShortcut.maxText ? .red : .secondary)
                    }
                }
            }
            Section {
                placeholder(IssuePrompt.numberPlaceholder, "The issue number, such as 1408.")
                placeholder(IssuePrompt.repositoryPlaceholder, "The repository, such as owner/name.")
                placeholder(IssuePrompt.urlPlaceholder, "The issue's https link.")
            } header: {
                Text("Placeholders")
            } footer: {
                Text("Tap one to add it at the end. The issue's title and body are never included, so text anyone can write on GitHub cannot steer the agent.")
            }
            Section {
                Button("Reset to Default") {
                    draft = IssuePrompt.defaultTemplate
                    store.setIssuePrompt(nil)
                }
                .disabled(store.customIssuePrompt == nil && draft == IssuePrompt.defaultTemplate)
            }
        }
        .navigationTitle("Issue Worktree Prompt")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            guard !loaded else { return }
            draft = store.issuePromptTemplate
            loaded = true
        }
        .onChange(of: editing) { _, focused in
            if !focused { save() }
        }
        // An edit synced from another device shows unless one is under way here.
        .onChange(of: store.issuePromptTemplate) { _, template in
            if !editing { draft = template }
        }
        .onDisappear { save() }
    }

    private func placeholder(_ token: String, _ meaning: LocalizedStringKey) -> some View {
        Button {
            draft += token
            save()
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: token).font(.body.monospaced()).foregroundStyle(.primary)
                Text(meaning).font(.caption).foregroundStyle(.secondary)
            }
        }
        .accessibilityHint(Text("Adds \(token) at the end of the prompt"))
    }

    /// Keeps the draft through the synced shortcuts. One that would be cut
    /// is not saved; the count below the field shows why. The same text
    /// as before changes nothing and offers nothing.
    private func save() {
        guard loaded, draft.unicodeScalars.count <= TextShortcut.maxText else { return }
        model.shortcuts.setIssuePrompt(draft)
    }
}
