import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

/// Who the avatar at the top of each tab shows.
struct AccountFaceTests {
    private func lease(_ login: String, host: String = "github.com") -> GitHubLease {
        GitHubLease(
            host: GitHubHost(host)!, login: login, token: GitHubToken("t"), expiresAt: nil, source: .sheprd,
            lender: "studio", lenderName: "Studio", received: GitHubFixtures.start
        )
    }

    private func lending(_ login: String, host: String = "github.com") -> GitHubLending {
        GitHubLending(computer: "Studio", accounts: [.init(host: host, login: login)])
    }

    @Test func theAccountSignedInOnThePhoneWinsOverALentOne() {
        let face = AccountFace.of(own: .signedIn(login: "octocat", access: .installed), leases: [lease("hubot")], lendings: [])
        #expect(face == .person(login: "octocat", picture: URL(string: "https://github.com/octocat.png?size=192")))
        #expect(face.initial == "O")
        #expect(AccountFace.of(own: .idle, leases: [lease("hubot")], lendings: []).login == "hubot")
    }

    @Test func aComputerOfferingItsAccountNamesThePersonBeforeAnythingIsLent() {
        let face = AccountFace.of(own: .idle, leases: [], lendings: [lending("octocat")])
        #expect(face == .person(login: "octocat", picture: URL(string: "https://github.com/octocat.png?size=192")))
    }

    @Test func gitHubsMarkWhileLoadingOrWhenNoAccountIsNamed() {
        #expect(AccountFace.of(own: nil, leases: [], lendings: []) == .unnamed)
        #expect(AccountFace.of(own: .idle, leases: [], lendings: [lending("")]) == .unnamed)
    }

    @Test func aPortraitWithNoGitHubConnection() {
        #expect(AccountFace.of(own: .idle, leases: [], lendings: []) == .nobody)
        #expect(AccountFace.nobody.initial == nil)
    }

    @Test func onlyAPlainGitHubDotComLoginGetsAPicture() {
        let enterprise = AccountFace.of(own: .idle, leases: [lease("octocat", host: "git.example.org")], lendings: [])
        #expect(enterprise == .person(login: "octocat", picture: nil))
        #expect(enterprise.initial == "O")
        #expect(AccountFace.of(own: .idle, leases: [lease("../evil")], lendings: []) == .person(login: "../evil", picture: nil))
        #expect(AccountFace.of(own: .idle, leases: [lease("app[bot]")], lendings: []) == .person(login: "app[bot]", picture: nil))
        #expect(AccountFace.of(own: .idle, leases: [lease("octo-cat_acme")], lendings: []).login == "octo-cat_acme")
        #expect(AccountFace.picture(for: "octo-cat_acme") != nil)
        #expect(AccountFace.picture(for: String(repeating: "a", count: 40)) == nil)
    }
}
