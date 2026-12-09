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
    /// Whether the person changed `draft` since it was last saved or synced:
    /// only such a draft is saved, so leaving an untouched field never undoes
    /// a template synced from another device.
    @State private var dirty = false
    @FocusState private var editing: Bool

    var body: some View {
        let store = model.shortcuts
        let length = draft.unicodeScalars.count
        List {
            Section {
                TextField("First prompt", text: typed, axis: .vertical)
                    .lineLimit(3...10)
                    .autocorrectionDisabled()
                    .focused($editing)
                    .accessibilityIdentifier("issue-prompt-template")
            } header: {
                Text("Issue Worktree")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Fills the first prompt when you create a worktree from a GitHub issue; you can still change it there. Your computers keep the same template, so Sheprd and your other devices share it.")
                    if dirty, store.issuePromptNeedsPlace(draft) {
                        // The template takes a place in the shortcut list.
                        Text("Not saved: computers keep at most \(TextShortcuts.maxCount) shortcuts, this one included. Delete a text shortcut and your prompt saves when you come back.")
                            .foregroundStyle(.red)
                    } else if store.isFull, store.customIssuePrompt == nil {
                        Text("Delete a text shortcut to keep your own template: computers keep at most \(TextShortcuts.maxCount) shortcuts, this one included.")
                            .foregroundStyle(.secondary)
                    }
                    if length > TextShortcut.maxText * 9 / 10 {
                        Text("\(length) of \(TextShortcut.maxText) characters")
                            .foregroundStyle(length >= TextShortcut.maxText ? .red : .secondary)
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
                    dirty = false
                    store.unsavedIssuePrompt = nil
                    store.setIssuePrompt(nil)
                }
                .disabled(store.customIssuePrompt == nil && draft == IssuePrompt.defaultTemplate)
            }
        }
        .navigationTitle("Issue Worktree Prompt")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            guard !loaded else { return }
            if let unsaved = store.unsavedIssuePrompt {
                draft = unsaved
                dirty = true
            } else {
                draft = store.issuePromptTemplate
            }
            loaded = true
            // A place may have been freed since the draft was left unsaved.
            save()
        }
        .onChange(of: editing) { _, focused in
            if !focused { save() }
        }
        // An edit synced from another device shows unless the person has
        // unsaved changes here.
        .onChange(of: store.issuePromptTemplate) { _, template in
            if !dirty { draft = template }
        }
        .onDisappear { save() }
    }

    /// The field's text; typing marks the draft as changed.
    private var typed: Binding<String> {
        Binding(
            get: { draft },
            set: { text in
                let text = Self.bounded(text)
                guard text != draft else { return }
                draft = text
                dirty = true
            }
        )
    }

    private func placeholder(_ token: String, _ meaning: LocalizedStringKey) -> some View {
        Button {
            draft = Self.bounded(draft + token)
            dirty = true
            save()
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: token).font(.body.monospaced()).foregroundStyle(.primary)
                Text(meaning).font(.caption).foregroundStyle(.secondary)
            }
        }
        .accessibilityHint(Text("Adds \(token) at the end of the prompt"))
    }

    /// At most what a computer keeps (`TextShortcut.maxText`), so a long
    /// paste is cut where the count shows rather than lost on leaving.
    private static func bounded(_ text: String) -> String {
        let scalars = text.unicodeScalars
        guard scalars.count > TextShortcut.maxText else { return text }
        var cut = String.UnicodeScalarView()
        cut.append(contentsOf: scalars.prefix(TextShortcut.maxText))
        return String(cut)
    }

    /// Keeps a changed draft through the synced shortcuts. An untouched draft
    /// offers nothing, so it cannot replace a newer synced template. One with
    /// no free shortcut place stays unsaved, in memory and marked in red,
    /// and saves once a place is free.
    private func save() {
        guard loaded, dirty else { return }
        let store = model.shortcuts
        if store.issuePromptNeedsPlace(draft) {
            store.unsavedIssuePrompt = draft
            return
        }
        store.setIssuePrompt(draft)
        store.unsavedIssuePrompt = nil
        dirty = false
    }
}
