import SheprdGitHub
import SwiftUI

/// Narrows the GitHub tab's Issues segment: scope (all recent, assigned to me,
/// created by me), open/closed state, and repository. It reads the filter and
/// the lists itself, taking nothing from the list it sits over: a menu drawn
/// again while open jumps back to its top, so it must not be redrawn each
/// time the list is.
struct IssueFilterMenu: View {
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()

    private var owners: [(owner: String, repositories: [String])] {
        GitHubDirect.shared.issueLists.lists?.owners ?? []
    }

    var body: some View {
        let filtered = !filter.isStandard
        Menu {
            Button("Show Open Issues", systemImage: "arrow.uturn.backward") { change { $0 = IssueFilter() } }
                .disabled(!filtered)
            Section("Show") {
                Picker("Show", selection: Binding(get: { filter.scope }, set: { value in change { $0.scope = value } })) {
                    Label("All Recent", systemImage: "clock").tag(IssueFilter.Scope.all)
                    Label("Assigned to Me", systemImage: "person.badge.clock").tag(IssueFilter.Scope.assigned)
                    Label("Created by Me", systemImage: "person").tag(IssueFilter.Scope.created)
                }
            }
            Section("State") {
                ForEach(IssueFilter.State.allCases) { state in
                    let look = IssueLook(state)
                    let on = filter.states.contains(state)
                    toggle(look.label, systemImage: look.symbol, on: on) { value in
                        change { if value { $0.states.insert(state) } else { $0.states.remove(state) } }
                    }
                    .disabled(on && filter.states.count == 1)
                }
            }
            repositories
        } label: {
            Image(systemName: filtered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
        .accessibilityLabel(filtered ? "Filter issues, filtered" : "Filter issues")
    }

    /// Whether recent issues come only from repositories the account
    /// contributes to, then an owner's repositories under it, with all of
    /// them first.
    private var repositories: some View {
        let owners = self.owners
        let names = Set(owners.flatMap { [$0.owner] + $0.repositories })
        return Section("Repositories") {
            toggle("Contributed To", systemImage: "person.crop.circle.badge.checkmark", on: filter.contributedOnly) { value in
                change { $0.contributedOnly = value }
            }
            if owners.count > 1 || owners.first.map({ $0.repositories.count > 1 }) == true || filter.repository != nil {
                if let chosen = filter.repository, !names.contains(chosen) {
                    repository(chosen, title: chosen)
                }
                ForEach(owners, id: \.owner) { owner in
                    let chosen = filter.repository.map { $0 == owner.owner || owner.repositories.contains($0) } ?? false
                    Menu {
                        repository(owner.owner, title: "All of \(owner.owner)")
                        Section {
                            ForEach(owner.repositories, id: \.self) { name in
                                repository(name, title: String(name.dropFirst(owner.owner.count + 1)))
                            }
                        }
                    } label: {
                        Label(owner.owner, systemImage: chosen ? "checkmark" : "folder")
                    }
                }
            }
        }
    }

    private func repository(_ name: String, title: String) -> some View {
        toggle(title, systemImage: nil, on: filter.repository == name) { value in change { $0.repository = value ? name : nil } }
    }

    private func toggle(_ title: String, systemImage: String?, on: Bool, set: @escaping @Sendable @MainActor (Bool) -> Void) -> some View {
        Toggle(isOn: Binding(get: { on }, set: set)) {
            if let systemImage { Label(title, systemImage: systemImage) } else { Text(verbatim: title) }
        }
        .menuActionDismissBehavior(systemImage == nil ? .automatic : .disabled)
    }

    private func change(_ edit: (inout IssueFilter) -> Void) {
        withAnimation(.snappy) { edit(&filter) }
    }
}
