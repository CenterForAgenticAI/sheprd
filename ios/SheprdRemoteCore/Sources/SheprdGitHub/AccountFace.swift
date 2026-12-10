import Foundation
import SheprdRemoteCore

/// Who the avatar at the top of each tab shows, as Android's does: the
/// GitHub account signed in on this phone, else the one a computer lent,
/// else one a computer offers (`github_hosts`), github.com first.
public enum AccountFace: Equatable, Sendable {
    /// No GitHub account anywhere: a portrait.
    case nobody
    /// GitHub's sign-in is still loading, or a computer offers an account
    /// without naming it: GitHub's mark.
    case unnamed
    /// A login, and its picture for a plain github.com login. Without one,
    /// or when it fails to load, the login's initial.
    case person(login: String, picture: URL?)

    /// `own` is nil until the phone's sign-in has said where it stands.
    public static func of(own: GitHubSignInState?, leases: [GitHubLease], lendings: [GitHubLending]) -> AccountFace {
        let accounts = GitHubHostAccount.accounts(own: own ?? .idle, ownExpiry: nil, leases: leases, lendings: lendings)
        if let github = accounts.first, let login = github.own?.login ?? github.lent?.login, !login.isEmpty {
            return .person(login: login, picture: picture(for: login))
        }
        // Only github.com serves pictures to anyone; Enterprise keeps the
        // initial.
        if let login = accounts.dropFirst().lazy.compactMap(\.lent?.login).first(where: { !$0.isEmpty }) {
            return .person(login: login, picture: nil)
        }
        if own == nil || lendings.contains(where: { !$0.accounts.isEmpty }) { return .unnamed }
        return .nobody
    }

    /// The login's first letter or digit, uppercased.
    public var initial: String? {
        guard case let .person(login, _) = self, let first = login.first(where: { $0.isLetter || $0.isNumber }) else { return nil }
        return String(first).uppercased()
    }

    public var login: String? {
        if case let .person(login, _) = self { return login }
        return nil
    }

    static func picture(for login: String) -> URL? {
        guard isLogin(login) else { return nil }
        return URL(string: "https://github.com/\(login).png?size=192")
    }

    /// GitHub's login rules, checked before a login goes in a URL: up to 39
    /// ASCII letters, digits, and hyphens, starting with a letter or digit,
    /// with the `_shortcode` suffix of a managed account.
    static func isLogin(_ login: String) -> Bool {
        let parts = login.split(separator: "_", maxSplits: 1, omittingEmptySubsequences: false)
        let plain: (Character) -> Bool = { $0.isASCII && ($0.isLetter || $0.isNumber) }
        guard let name = parts.first, (1...39).contains(name.count), let first = name.first, plain(first),
              name.allSatisfy({ plain($0) || $0 == "-" })
        else { return false }
        guard parts.count == 2 else { return true }
        return !parts[1].isEmpty && parts[1].allSatisfy(plain)
    }
}
