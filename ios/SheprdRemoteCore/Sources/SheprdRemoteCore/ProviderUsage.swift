import Foundation

/// Connected LLM providers and their plan usage windows on one computer,
/// decoded from `GET /api/v2/usage` and `POST /api/v2/usage/refresh`.
public struct ProviderUsage: Codable, Equatable, Sendable {
    public let enabled: Bool
    public let updatedMs: UInt64?
    public let busy: Bool
    public let error: String?
    public let providers: [ProviderReading]

    public init(
        enabled: Bool = true,
        updatedMs: UInt64? = nil,
        busy: Bool = false,
        error: String? = nil,
        providers: [ProviderReading] = []
    ) {
        self.enabled = enabled
        self.updatedMs = updatedMs
        self.busy = busy
        self.error = error
        self.providers = providers
    }

    enum CodingKeys: String, CodingKey {
        case enabled, busy, error, providers
        case updatedMs = "updated_ms"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        updatedMs = try container.decodeIfPresent(UInt64.self, forKey: .updatedMs)
        busy = try container.decodeIfPresent(Bool.self, forKey: .busy) ?? false
        error = try container.decodeIfPresent(String.self, forKey: .error)
        providers = try container.decodeIfPresent([ProviderReading].self, forKey: .providers) ?? []
    }

    public var updatedDate: Date? {
        updatedMs.map { Date(timeIntervalSince1970: Double($0) / 1000.0) }
    }

    /// Providers sorted so the most overused / tightest appear first, keeping
    /// original registry order on ties.
    public func sortedProviders(at now: Date = .now) -> [ProviderReading] {
        providers.enumerated().sorted { lhs, rhs in
            let lOver = lhs.element.isOverusing(at: now)
            let rOver = rhs.element.isOverusing(at: now)
            if lOver != rOver { return lOver }
            let lUrgency = lhs.element.urgency(at: now)
            let rUrgency = rhs.element.urgency(at: now)
            if lUrgency != rUrgency { return lUrgency > rUrgency }
            return lhs.offset < rhs.offset
        }.map(\.element)
    }
}

/// One connected or configured AI provider on a computer.
public struct ProviderReading: Codable, Equatable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let email: String?
    public let plan: String?
    public let windows: [UsageWindow]
    public let balances: [UsageBalance]
    public let error: String?
    public let accessNeeded: Bool
    public let dashboardURL: String?
    public let statusURL: String?

    public init(
        id: String,
        name: String,
        email: String? = nil,
        plan: String? = nil,
        windows: [UsageWindow] = [],
        balances: [UsageBalance] = [],
        error: String? = nil,
        accessNeeded: Bool = false,
        dashboardURL: String? = nil,
        statusURL: String? = nil
    ) {
        self.id = id
        self.name = name
        self.email = email
        self.plan = plan
        self.windows = windows
        self.balances = balances
        self.error = error
        self.accessNeeded = accessNeeded
        self.dashboardURL = dashboardURL
        self.statusURL = statusURL
    }

    enum CodingKeys: String, CodingKey {
        case id, name, email, plan, windows, balances, error
        case accessNeeded = "access_needed"
        case dashboardURL = "dashboard_url"
        case statusURL = "status_url"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        email = try container.decodeIfPresent(String.self, forKey: .email)
        plan = try container.decodeIfPresent(String.self, forKey: .plan)
        windows = try container.decodeIfPresent([UsageWindow].self, forKey: .windows) ?? []
        balances = try container.decodeIfPresent([UsageBalance].self, forKey: .balances) ?? []
        error = try container.decodeIfPresent(String.self, forKey: .error)
        accessNeeded = try container.decodeIfPresent(Bool.self, forKey: .accessNeeded) ?? false
        dashboardURL = try container.decodeIfPresent(String.self, forKey: .dashboardURL)
        statusURL = try container.decodeIfPresent(String.self, forKey: .statusURL)
    }

    public var hasNumbers: Bool {
        !windows.isEmpty || !balances.isEmpty
    }

    public var tightestWindow: UsageWindow? {
        windows.max { $0.usedPercent < $1.usedPercent }
    }

    public func isOverusing(at now: Date = .now) -> Bool {
        windows.contains { $0.isOverusing(at: now) }
    }

    public func urgency(at now: Date = .now) -> Double {
        let maxUsed = tightestWindow?.usedPercent ?? 0
        let maxProjected = windows.compactMap { $0.pace(at: now)?.projectedPercent }.max() ?? 0
        return max(maxUsed, min(maxProjected, 200))
    }

    public func status(at now: Date = .now) -> ProviderHealthStatus {
        if windows.contains(where: { $0.usedPercent >= 100 }) {
            return .ranOut
        }
        if isOverusing(at: now) {
            return .overusing
        }
        if let tightest = tightestWindow, tightest.severity == .warning {
            return .high
        }
        if accessNeeded {
            return .keychainNeeded
        }
        if !hasNumbers && error != nil {
            return .error
        }
        return .healthy
    }
}

public enum ProviderHealthStatus: Equatable, Sendable {
    case healthy
    case high
    case overusing
    case ranOut
    case keychainNeeded
    case error

    public var label: String {
        switch self {
        case .healthy: "Connected"
        case .high: "High"
        case .overusing: "Overusing"
        case .ranOut: "Ran out"
        case .keychainNeeded: "Keychain"
        case .error: "Error"
        }
    }
}

public enum WindowKind: String, Codable, Equatable, Hashable, Sendable {
    case session
    case daily
    case weekly
    case monthly
    case named

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = Self(rawValue: raw) ?? .named
    }
}

public enum UsageSeverity: Equatable, Sendable {
    case normal
    case warning
    case critical

    public init(usedPercent: Double) {
        if usedPercent >= 80 {
            self = .critical
        } else if usedPercent >= 60 {
            self = .warning
        } else {
            self = .normal
        }
    }
}

public struct UsagePace: Equatable, Sendable {
    public enum Standing: Equatable, Sendable {
        case reserve(Int)
        case deficit(Int)
        case even
    }

    /// Percent an even spend across the window would have used by now.
    public let expectedPercent: Double
    /// Remaining time until exhaustion at the current rate, if before reset.
    public let runsOutIn: TimeInterval?
    /// `expectedPercent - usedPercent` (negative means ahead of pace / overusing).
    public let margin: Double
    /// Projected usage % at reset at the current rate.
    public let projectedPercent: Double

    public var standing: Standing {
        if margin >= 0.5 { return .reserve(Int(margin.rounded())) }
        if margin <= -0.5 { return .deficit(Int((-margin).rounded())) }
        return .even
    }

    /// True when projected to run out before reset or noticeably ahead of pace.
    public var isOverusing: Bool {
        runsOutIn != nil || margin <= -5.0
    }

    public func describe(usedPercent: Double) -> String {
        if usedPercent >= 100 {
            return "Ran out"
        }
        let standingText = switch standing {
        case let .reserve(pct): "\(pct)% in reserve"
        case let .deficit(pct): "\(pct)% in deficit"
        case .even: "On pace"
        }
        let outlookText = runsOutIn.map { "Runs out in \(UsageWindow.countdown($0))" } ?? "Lasts until reset"
        return "\(standingText) · \(outlookText)"
    }
}

/// One limit window (Session 5h, Daily, Weekly, Monthly, or model-specific).
public struct UsageWindow: Codable, Equatable, Sendable {
    public let kind: WindowKind
    public let label: String
    public let usedPercent: Double
    public let resetsAtMs: UInt64?
    public let lengthSeconds: UInt64?

    public init(
        kind: WindowKind,
        label: String,
        usedPercent: Double,
        resetsAtMs: UInt64? = nil,
        lengthSeconds: UInt64? = nil
    ) {
        self.kind = kind
        self.label = label
        self.usedPercent = min(max(usedPercent, 0), 100)
        self.resetsAtMs = resetsAtMs
        self.lengthSeconds = lengthSeconds
    }

    enum CodingKeys: String, CodingKey {
        case kind, label
        case usedPercent = "used_percent"
        case resetsAtMs = "resets_at_ms"
        case lengthSeconds = "length_seconds"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        kind = try container.decodeIfPresent(WindowKind.self, forKey: .kind) ?? .named
        label = try container.decode(String.self, forKey: .label)
        let rawUsed = try container.decode(Double.self, forKey: .usedPercent)
        usedPercent = rawUsed.isFinite ? min(max(rawUsed, 0), 100) : 0
        resetsAtMs = try container.decodeIfPresent(UInt64.self, forKey: .resetsAtMs)
        lengthSeconds = try container.decodeIfPresent(UInt64.self, forKey: .lengthSeconds)
    }

    public var percentUsed: Int {
        Int(usedPercent.rounded())
    }

    public var percentLeft: Int {
        max(0, 100 - min(percentUsed, 100))
    }

    public var severity: UsageSeverity {
        UsageSeverity(usedPercent: usedPercent)
    }

    public var resetsAt: Date? {
        resetsAtMs.map { Date(timeIntervalSince1970: Double($0) / 1000.0) }
    }

    public func resetsIn(at now: Date = .now) -> TimeInterval? {
        guard let resetsAt else { return nil }
        return max(0, resetsAt.timeIntervalSince(now))
    }

    /// Matches `sheprd_usage::model::Window::pace(now)`: returns nil until at
    /// least 1% of the window has elapsed or if reset/length are unknown.
    public func pace(at now: Date = .now) -> UsagePace? {
        guard let lengthSeconds, lengthSeconds > 0, let resetsAt else { return nil }
        let length = Double(lengthSeconds)
        let left = resetsAt.timeIntervalSince(now)
        guard left > 0, left <= length else { return nil }
        let elapsed = length - left
        guard elapsed >= length / 100.0 else { return nil }
        let expected = (elapsed / length) * 100.0
        let runsOut: TimeInterval?
        if usedPercent > 0 {
            let rate = usedPercent / elapsed
            let full = (100.0 - usedPercent) / rate
            runsOut = full < left ? max(0, full) : nil
        } else {
            runsOut = nil
        }
        let projected = expected > 0 ? (usedPercent / expected) * 100.0 : usedPercent
        return UsagePace(
            expectedPercent: expected,
            runsOutIn: runsOut,
            margin: expected - usedPercent,
            projectedPercent: projected
        )
    }

    /// True when the window is in critical usage (>= 80%), ran out, or pacing
    /// ahead of an even spend / projected to run out before reset.
    public func isOverusing(at now: Date = .now) -> Bool {
        if usedPercent >= 80 { return true }
        return pace(at: now)?.isOverusing ?? false
    }

    /// `47m`, `2h 53m`, `4d 11h`: matches desktop `sheprd_usage::model::countdown`.
    public static func countdown(_ seconds: TimeInterval) -> String {
        let totalMinutes = Int(ceil(max(0, seconds) / 60.0))
        let days = totalMinutes / 1440
        let hours = (totalMinutes / 60) % 24
        let minutes = totalMinutes % 60
        if days > 0 {
            return "\(days)d \(hours)h"
        }
        if hours > 0 {
            return "\(hours)h \(minutes)m"
        }
        return "\(minutes)m"
    }
}

/// Money or credit balance reported by a provider.
public struct UsageBalance: Codable, Equatable, Sendable {
    public let label: String
    public let text: String
    public let remainingPercent: Double?

    public init(label: String, text: String, remainingPercent: Double? = nil) {
        self.label = label
        self.text = text
        self.remainingPercent = remainingPercent.map { min(max($0, 0), 100) }
    }

    enum CodingKeys: String, CodingKey {
        case label, text
        case remainingPercent = "remaining_percent"
    }
}

/// Fleet-wide summary across all paired computers for Settings and header chips.
public struct ProviderUsageSummary: Equatable, Sendable {
    public let connected: Int
    public let overusing: Int
    public let highestUsedPercent: Int?

    /// Totals across computers, counting an account signed in on several of them once.
    public init(snapshots: [ProviderUsage], at now: Date = .now) {
        let all = ProviderAccounts.merge(snapshots).map(\.reading)
        connected = all.filter { $0.hasNumbers || $0.accessNeeded }.count
        overusing = all.filter { $0.isOverusing(at: now) }.count
        highestUsedPercent = all.compactMap { $0.tightestWindow?.percentUsed }.max()
    }

    public var settingsValue: String? {
        guard connected > 0 else { return nil }
        if overusing > 0 {
            return "\(overusing) overusing"
        }
        return connected == 1 ? "1 connected" : "\(connected) connected"
    }
}
