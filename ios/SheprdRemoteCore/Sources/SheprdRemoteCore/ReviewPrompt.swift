import Foundation

/// When to ask the store for its rating prompt: after enough use, never
/// soon after trouble, and rarely. It counts on this phone only, and never
/// asks what the person thinks first: Google Play forbids that question and
/// Apple disallows custom review prompts. Android keeps the same rules in
/// `ReviewPrompt.kt`.
public struct ReviewPrompt: Codable, Equatable, Sendable {
    /// Where it is kept.
    public static let key = "reviewPrompt"
    /// Different days the app was used, before asking.
    public static let daysNeeded = 5
    /// Finished chats read, before asking.
    public static let readsNeeded = 10
    /// How long to wait before asking again.
    public static let betweenAsks: TimeInterval = 120 * 86400
    /// How long a lost connection or a crash holds the question back.
    public static let afterTrouble: TimeInterval = 7 * 86400

    /// Days of use and chats read since the last time it asked.
    public private(set) var days = 0
    public private(set) var reads = 0
    private var lastDay: Date?
    private var asked: Date?
    private var trouble: Date?

    public init() {}

    /// The app came to the front.
    public mutating func used(now: Date = .now, calendar: Calendar = .current) {
        let day = calendar.startOfDay(for: now)
        guard day != lastDay else { return }
        lastDay = day
        days += 1
    }

    /// The person left a chat whose agent had finished.
    public mutating func readFinishedChat() { reads += 1 }

    /// The app crashed, or lost the computer being read, at `date`.
    public mutating func hadTrouble(at date: Date = .now) {
        trouble = max(trouble ?? date, date)
    }

    /// The store was asked; asking again takes as much use as the first time.
    public mutating func didAsk(now: Date = .now) {
        asked = now
        days = 0
        reads = 0
    }

    public func due(now: Date = .now) -> Bool {
        guard days >= Self.daysNeeded, reads >= Self.readsNeeded else { return false }
        if let asked, now.timeIntervalSince(asked) < Self.betweenAsks { return false }
        if let trouble, now.timeIntervalSince(trouble) < Self.afterTrouble { return false }
        return true
    }
}

/// Where Settings sends what people think of the app.
public enum AppFeedback {
    /// The App Store page where a review is written.
    public static let reviewURL = URL(string: "https://apps.apple.com/app/id6828536568?action=write-review")!

    /// The short GitHub form for the phone apps. Issues are public, so it
    /// fills in versions only, never a computer's name or a chat's words.
    public static func issueURL(version: String, system: String) -> URL? {
        var parts = URLComponents(string: "https://github.com/sheprd-labs/sheprd/issues/new")
        parts?.queryItems = [
            URLQueryItem(name: "template", value: "mobile_report.yml"),
            URLQueryItem(name: "version", value: version),
            URLQueryItem(name: "system", value: system),
        ]
        return parts?.url
    }
}
