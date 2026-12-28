import Foundation

/// Which apps an agent with an "App windows" key may see, and how much of
/// their text it is told. Pure, so tests need no desktop.
enum AppRules {
    /// Apps that approve what agents do, hold credentials or change this
    /// Mac's permissions. Each covers its own ID and those below it.
    private static let offLimits = [
        // Sheprd, this helper, Moonframe and the apps bundled under its ID,
        // such as Simple: their chats ask the person to approve an agent's work.
        "so.pen", "dev.moonframe",
        "com.apple.systempreferences", "com.apple.securityagent", "com.apple.loginwindow",
        "com.apple.localauthentication", "com.apple.keychainaccess", "com.apple.passwords",
        "com.1password", "com.agilebits", "com.bitwarden", "com.dashlane", "com.lastpass",
        "org.keepassxc", "me.proton.pass",
    ]

    /// A program with no bundle ID can't be told from one of those above, such
    /// as a development build, so it is left out too.
    static func readable(bundle: String?) -> Bool {
        guard let bundle = bundle?.lowercased(), !bundle.isEmpty else { return false }
        return !offLimits.contains { bundle == $0 || bundle.hasPrefix($0 + ".") }
    }

    /// `text` without the space around it, cut to `limit` characters; nothing
    /// if none is left.
    static func shown(_ text: String?, limit: Int) -> String? {
        guard let text = text?.prefix(limit * 2).trimmingCharacters(in: .whitespacesAndNewlines),
              !text.isEmpty else { return nil }
        return text.count > limit ? text.prefix(limit) + "…" : text
    }
}

/// What a read of a window keeps, by the caller's own words.
struct ElementFilter {
    static let most = 1000
    let role: String?
    let query: String?
    let limit: Int

    init(role: String? = nil, query: String? = nil, limit: Int? = nil) {
        self.role = role?.lowercased()
        self.query = query?.lowercased()
        self.limit = min(Self.most, max(1, limit ?? 300))
    }

    func keeps(role: String, texts: [String?]) -> Bool {
        if let wanted = self.role, wanted != role.lowercased() { return false }
        guard let query else { return true }
        return texts.contains { $0?.lowercased().contains(query) == true }
    }
}
