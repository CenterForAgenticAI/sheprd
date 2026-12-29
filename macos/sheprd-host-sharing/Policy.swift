import Foundation

/// The owner creates grants locally. Neither the caller's MCP name nor any
/// request parameter participates in a permission decision.
struct Grant: Identifiable {
    let id: String
    let label: String
    enum Approval: String, CaseIterable {
        case ask = "Ask every session"
        case hour = "Trust for one hour"
        case permanent = "Until revoked"
    }
    /// What a key is for. Only control includes another: the display.
    enum Access: String, CaseIterable {
        case view, apps, control

        var title: String {
            switch self {
            case .view: "View main display"
            case .apps: "Read app windows"
            case .control: "View and control"
            }
        }

        /// As a question asks for it: "Allow Moltis to … this Mac?"
        var asked: String {
            switch self {
            case .view: "view"
            case .apps: "read app windows on"
            case .control: "view and control"
            }
        }

        /// Whether a key for this may do what `needed` covers. Someone who
        /// controls the Mac also looks at its display.
        func allows(_ needed: Access) -> Bool {
            self == needed || (self == .control && needed == .view)
        }
    }
    let approval: Approval
    let access: Access
    var saved: Bool { approval == .permanent }

    static func validLabel(_ label: String) -> Bool {
        !label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
        label.count <= 32 && label.utf8.count <= 128 &&
        !label.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
    }

    var bridgeScope: String {
        (saved ? "" : "temporary-") + access.rawValue + ":" + id
    }
}

struct Principal: Equatable {
    let token: String
    let session: String
}

struct SharingPolicy {
    enum Decision: String { case active, pending, denied, busy }
    private(set) var grants: [String: Grant] = [:]
    private(set) var active: Principal?
    private(set) var pending: Principal?
    // Fresh for every request, even if the same MCP session asks again.
    private(set) var requestID = UUID()

    func phoneSession(now: TimeInterval) -> [String: Any]? {
        guard running, !needsExpiry(now: now), let who = active ?? pending,
              let grant = grants[who.token] else { return nil }
        var session: [String: Any] = ["id": requestID.uuidString, "label": grant.label, "active": active != nil]
        // A phone that knows only viewing and control must not show this as
        // either: without `control` it refuses the request.
        if grant.access == .apps { session["access"] = grant.access.rawValue }
        else { session["control"] = grant.access == .control }
        return session
    }

    func canWatch(_ id: UUID, now: TimeInterval) -> Bool {
        running && id == requestID && active != nil && !needsExpiry(now: now)
    }

    mutating func review(_ id: UUID, allow: Bool, now: TimeInterval) -> Principal? {
        guard id == requestID, let who = pending, !needsExpiry(now: now) else { return nil }
        decide(who, allow: allow, now: now)
        return who
    }

    private var pendingUntil: TimeInterval = 0
    private var idleUntil: TimeInterval = 0
    private var settlesUntil: TimeInterval = 0
    private var temporaryUntil: TimeInterval = .infinity
    var hasSaved: Bool { grants.values.contains(where: \.saved) }
    private(set) var running = false

    mutating func add(_ grant: Grant) {
        guard !running, grants.count < 8, !grant.id.isEmpty, grants[grant.id] == nil else { return }
        grants[grant.id] = grant
    }

    mutating func begin(now: TimeInterval) {
        guard !running, !grants.isEmpty else { return }
        temporaryUntil = now + 3600
        running = true
    }

    // Stopping never auto-resumes a session. Saved keys can be used again
    // only after the owner explicitly starts a new sharing window.
    mutating func stop() {
        let saved = grants.filter { $0.value.saved }
        self = SharingPolicy()
        grants = saved
    }

    mutating func revoke(_ id: String) {
        grants.removeValue(forKey: id)
        if pending?.token == id { pending = nil }
        if active?.token == id { active = nil }
        if grants.isEmpty { running = false }
    }

    func needsExpiry(now: TimeInterval) -> Bool {
        running && (now >= temporaryUntil || (pending != nil && now >= pendingUntil)
                    || (active != nil && now >= idleUntil))
    }

    mutating func expire(now: TimeInterval) {
        guard running else { return }
        if now >= temporaryUntil {
            temporaryUntil = .infinity
            for grant in grants.values where !grant.saved { revoke(grant.id) }
        }
        if now >= pendingUntil { pending = nil }
        if now >= idleUntil { active = nil }
    }

    mutating func request(_ who: Principal, now: TimeInterval) -> Decision {
        expire(now: now)
        guard running, let grant = grants[who.token], !who.session.isEmpty else { return .denied }
        if let active { return active == who ? .active : .busy }
        if let pending { return pending == who ? .pending : .busy }
        requestID = UUID()
        settlesUntil = 0
        if grant.approval != .ask {
            active = who
            idleUntil = now + 300
            return .active
        }
        pending = who
        pendingUntil = now + 60
        return .pending
    }

    /// `here` when the person answered on this Mac, with its own pointer.
    mutating func decide(_ who: Principal, allow: Bool, here: Bool = false, now: TimeInterval) {
        expire(now: now)
        guard running, pending == who, active == nil, grants[who.token] != nil else { return }
        pending = nil
        if allow {
            active = who
            idleUntil = now + 300
            settlesUntil = here ? now + 5 : 0
        } else {
            // A denied agent cannot bring back the prompt by polling.
            revoke(who.token)
        }
    }

    mutating func release(_ who: Principal) {
        if active == who { active = nil }
        if pending == who { pending = nil }
    }

    /// Whether the person's own typing and pointer end the session. An agent
    /// that reads app windows shares neither with them, so they work on. One
    /// that views stays while the pointer that allowed it here moves off the
    /// button. One that controls never does: a moved pointer takes over.
    func endsOnLocalInput(moved: Bool, now: TimeInterval) -> Bool {
        guard let active, let access = grants[active.token]?.access else { return false }
        return switch access {
        case .apps: false
        case .view: !(moved && now < settlesUntil)
        case .control: true
        }
    }

    mutating func authorize(_ who: Principal, for needed: Grant.Access, now: TimeInterval) -> Bool {
        expire(now: now)
        guard running, active == who, let grant = grants[who.token],
              grant.access.allows(needed) else { return false }
        idleUntil = now + 300
        return true
    }
}
