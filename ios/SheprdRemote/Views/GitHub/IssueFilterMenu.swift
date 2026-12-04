import SheprdGitHub
import SwiftUI

/// Narrows the GitHub tab's Issues segment: scope (all recent, assigned to me,
/// created by me), open/closed state, and repository. A `StableMenu`, so the
/// list redrawing beneath it, as agents report or a refresh sets the lists
/// again, leaves an open menu where it was scrolled.
struct IssueFilterMenu: View {
    @AppStorage(IssueFilter.key) private var filter = IssueFilter()

    var body: some View {
        let filtered = !filter.isStandard
        StableMenu(
            systemImage: filtered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
            accessibilityLabel: filtered ? "Filter issues, filtered" : "Filter issues",
            entries: entries(owners: OwnerRepositories.of(GitHubDirect.shared.issueLists.lists?.owners ?? []))
        )
    }

    private func entries(owners: [OwnerRepositories]) -> [MenuEntry] {
        let filter = self.filter
        let scopes: [(IssueFilter.Scope, String, String)] = [
            (.all, "All Recent", "clock"),
            (.assigned, "Assigned to Me", "person.badge.clock"),
            (.created, "Created by Me", "person"),
        ]
        var repositories: [MenuEntry] = [
            .toggle("Contributed To", systemImage: "person.crop.circle.badge.checkmark", isOn: filter.contributedOnly,
                    keepsMenuOpen: true) { value in change { $0.contributedOnly = value } },
        ]
        if owners.count > 1 || owners.first.map({ $0.repositories.count > 1 }) == true || filter.repository != nil {
            repositories += OwnerRepositories.entries(owners, chosen: filter.repository) { name in
                change { $0.repository = name }
            }
        }
        return [
            .button("Show Open Issues", systemImage: "arrow.uturn.backward", isDisabled: filter.isStandard) {
                change { $0 = IssueFilter() }
            },
            .section("Show", scopes.map { scope, title, symbol in
                .button(title, systemImage: symbol, isOn: filter.scope == scope) { change { $0.scope = scope } }
            }),
            .section("State", IssueFilter.State.allCases.map { state in
                let look = IssueLook(state)
                let on = filter.states.contains(state)
                // The last state left stays: none would list nothing.
                return .toggle(look.label, systemImage: look.symbol, isOn: on, isDisabled: on && filter.states.count == 1,
                               keepsMenuOpen: true) { value in
                    change { if value { $0.states.insert(state) } else { $0.states.remove(state) } }
                }
            }),
            .section("Repositories", repositories),
        ]
    }

    private func change(_ edit: (inout IssueFilter) -> Void) {
        withAnimation(.snappy) { edit(&filter) }
    }
}
