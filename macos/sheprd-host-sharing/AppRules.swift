import Foundation

/// How much of an app's text an agent with an "App windows" key is told. Pure,
/// so tests need no desktop.
enum AppRules {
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
