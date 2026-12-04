import SheprdGitHub
import SwiftUI

/// Narrows the Pull Requests tab, from beside its sort menu as Home's
/// filter is: to pull requests in some states, one section, and one
/// owner's repositories or one. Filled while it lists other than the open
/// pull requests of both sections on every repository. A `StableMenu`, so
/// the list redrawing beneath it leaves an open menu where it was scrolled.
struct PullRequestFilterMenu: View {
    @AppStorage(PullRequestFilter.key) private var filter = PullRequestFilter()

    var body: some View {
        let filtered = !filter.isStandard
        StableMenu(
            systemImage: filtered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
            accessibilityLabel: filtered ? "Filter pull requests, filtered" : "Filter pull requests",
            entries: entries(owners: OwnerRepositories.of(GitHubDirect.shared.lists.lists?.owners ?? []))
        )
    }

    /// States and sections are ticked several at a time, so the menu stays
    /// open for them; a repository, chosen alone, closes it.
    private func entries(owners: [OwnerRepositories]) -> [MenuEntry] {
        let filter = self.filter
        var entries: [MenuEntry] = [
            .button("Show Open Pull Requests", systemImage: "arrow.uturn.backward", isDisabled: filter.isStandard) {
                change { $0 = PullRequestFilter() }
            },
            .section("State", PullRequestFilter.State.allCases.map { state in
                let look = PullRequestLook(state)
                let on = filter.states.contains(state)
                // The last state left stays: none would list nothing.
                return .toggle(look.label, systemImage: look.symbol, isOn: on, isDisabled: on && filter.states.count == 1,
                               keepsMenuOpen: true) { value in
                    change { if value { $0.states.insert(state) } else { $0.states.remove(state) } }
                }
            }),
            .section("Show", [
                .toggle("Review Requested", systemImage: "eye", isOn: filter.showsReviewRequested,
                        isDisabled: filter.showsReviewRequested && !filter.showsMine, keepsMenuOpen: true) { value in
                    change { $0.showsReviewRequested = value }
                },
                .toggle("Mine", systemImage: "person", isOn: filter.showsMine,
                        isDisabled: filter.showsMine && !filter.showsReviewRequested, keepsMenuOpen: true) { value in
                    change { $0.showsMine = value }
                },
            ]),
        ]
        if owners.count > 1 || owners.first.map({ $0.repositories.count > 1 }) == true || filter.repository != nil {
            entries.append(.section("Repositories", OwnerRepositories.entries(owners, chosen: filter.repository) { name in
                change { $0.repository = name }
            }))
        }
        return entries
    }

    private func change(_ edit: (inout PullRequestFilter) -> Void) {
        withAnimation(.snappy) { edit(&filter) }
    }
}

/// An owner's repositories, as the filter menus offer them.
struct OwnerRepositories: Equatable {
    var owner: String
    var repositories: [String]

    static func of(_ owners: [(owner: String, repositories: [String])]) -> [Self] {
        owners.map { Self(owner: $0.owner, repositories: $0.repositories) }
    }

    /// Each owner's repositories under it, with all of them first. One
    /// `chosen` that the lists no longer hold stays offered, so it can be
    /// cleared. `choose` gets the owner or repository picked, or nil when
    /// the one chosen is picked again.
    static func entries(_ owners: [Self], chosen: String?, choose: @escaping (String?) -> Void) -> [MenuEntry] {
        func repository(_ name: String, title: String) -> MenuEntry {
            .toggle(title, isOn: chosen == name) { choose($0 ? name : nil) }
        }
        let names = Set(owners.flatMap { [$0.owner] + $0.repositories })
        var entries: [MenuEntry] = []
        if let chosen, !names.contains(chosen) {
            entries.append(repository(chosen, title: chosen))
        }
        for owner in owners {
            let picked = chosen.map { $0 == owner.owner || owner.repositories.contains($0) } ?? false
            entries.append(.submenu(owner.owner, systemImage: picked ? "checkmark" : "folder", [
                repository(owner.owner, title: "All of \(owner.owner)"),
                .section(nil, owner.repositories.map { name in
                    repository(name, title: String(name.dropFirst(owner.owner.count + 1)))
                }),
            ]))
        }
        return entries
    }
}

extension PullRequestLook {
    init(_ state: PullRequestFilter.State) {
        self = switch state {
        case .open: .open
        case .draft: .draft
        case .merged: .merged
        case .closed: .closed
        }
    }
}
