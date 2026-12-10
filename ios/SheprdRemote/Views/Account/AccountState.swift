import SheprdGitHub
import SheprdRemoteCore
import SwiftUI

/// Who the avatar shows (`AccountFace`), followed from the phone's GitHub
/// sign-in, the tokens computers lent it, and the accounts their `home`
/// offers. One per window, beside its `WindowState`.
@MainActor
@Observable
final class AccountState {
    private(set) var face = AccountFace.unnamed
    /// Nil until the sign-in has said where it stands: the avatar shows
    /// GitHub's mark meanwhile.
    private var own: GitHubSignInState?
    private var leases: [GitHubLease] = []
    private var lendings: [GitHubLending] = []

    /// Follows the sign-in for as long as the window lasts.
    func follow() async {
        guard let signIn = await GitHubReads.reader.signIn else {
            own = .idle
            refresh()
            return
        }
        for await state in await signIn.states() {
            own = state
            await reloadLeases()
        }
    }

    /// What computers offer changed, or a read may have borrowed a token.
    func update(from fleet: Fleet) async {
        lendings = fleet.machines
            .sorted { ($0.updated ?? .distantPast) > ($1.updated ?? .distantPast) }
            .map { GitHubLending(computer: $0.computer.name, accounts: $0.home?.githubHosts ?? []) }
        await reloadLeases()
    }

    private func reloadLeases() async {
        leases = await GitHubReads.reader.tokens.all()
        refresh()
    }

    private func refresh() {
        var next = AccountFace.of(own: own, leases: leases, lendings: lendings)
        #if DEBUG
        // `-accountFace nobody|unnamed|broken|LOGIN` shows that avatar,
        // for screenshots without anyone's account.
        switch UserDefaults.standard.string(forKey: "accountFace") {
        case nil: break
        case "nobody": next = .nobody
        case "unnamed": next = .unnamed
        case "broken": next = .person(login: "octocat", picture: URL(string: "https://invalid.example/missing.png"))
        case let login?: next = .of(own: .signedIn(login: login, access: .unknown), leases: [], lendings: [])
        }
        #endif
        if next != face { face = next }
    }
}
