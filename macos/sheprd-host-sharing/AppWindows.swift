import AppKit
import CryptoKit
import ScreenCaptureKit

/// Reads the windows of other apps where they are: nothing here raises one,
/// moves the pointer or sends input. Everything an agent may ask goes through
/// `AppWindow.find` or `AppWindow.all`, which leave out the apps of `AppRules`.
struct AppWindow {
    let id: CGWindowID
    let pid: pid_t
    let app: String
    let bundle: String
    let title: String
    let frame: CGRect
    let onScreen: Bool

    /// The ordinary windows an agent may see, front to back. The window server
    /// is asked, never each app, so one that hangs does not hold up the list.
    static func all() -> [AppWindow] {
        let options: CGWindowListOption = [.optionAll, .excludeDesktopElements]
        let rows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
        var apps: [pid_t: NSRunningApplication?] = [:]
        return rows.compactMap { row in
            guard row[kCGWindowLayer as String] as? Int == 0,
                  row[kCGWindowSharingState as String] as? Int != 0,
                  row[kCGWindowAlpha as String] as? Double ?? 1 > 0,
                  let id = row[kCGWindowNumber as String] as? CGWindowID,
                  let pid = row[kCGWindowOwnerPID as String] as? pid_t, pid != getpid(),
                  let bounds = row[kCGWindowBounds as String] as? NSDictionary,
                  let frame = CGRect(dictionaryRepresentation: bounds), frame.width > 40, frame.height > 40
            else { return nil }
            let title = AppRules.shown(row[kCGWindowName as String] as? String, limit: 200) ?? ""
            let onScreen = row[kCGWindowIsOnscreen as String] as? Bool ?? false
            // Apps keep windows they never show; those have no title.
            guard onScreen || !title.isEmpty else { return nil }
            let app = apps[pid] ?? NSRunningApplication(processIdentifier: pid)
            apps[pid] = app
            guard let app, app.activationPolicy != .prohibited, AppRules.readable(bundle: app.bundleIdentifier) else {
                return nil
            }
            return AppWindow(id: id, pid: pid, app: app.localizedName ?? "", bundle: app.bundleIdentifier ?? "",
                             title: title, frame: frame, onScreen: onScreen)
        }
    }

    static func find(_ value: Any?) throws -> AppWindow {
        guard let id = value as? Int, let window = all().first(where: { Int($0.id) == id }) else {
            throw Refusal.invalid("No such window. Call host_apps again.")
        }
        return window
    }

    var fields: [String: Any] {
        ["window": Int(id), "title": title, "frame": numbers(frame), "on_screen": onScreen]
    }
}

/// x, y, width and height. An app says where its elements are: any number.
private func numbers(_ frame: CGRect) -> [Int] {
    [frame.minX, frame.minY, frame.width, frame.height].map {
        $0.isFinite ? Int(min(max($0, -100_000), 100_000).rounded()) : 0
    }
}

/// The most windows listed at once.
private let mostWindows = 200

/// The apps with windows, the one with the frontmost window first.
func listApps() -> [String: Any] {
    let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
    var order: [pid_t] = []
    var windows: [pid_t: [AppWindow]] = [:]
    let all = AppWindow.all()
    for window in all.prefix(mostWindows) {
        if windows[window.pid] == nil { order.append(window.pid) }
        windows[window.pid, default: []].append(window)
    }
    let apps: [[String: Any]] = order.compactMap { pid in
        guard let own = windows[pid], let first = own.first else { return nil }
        return ["app": first.app, "bundle": first.bundle, "in_front": pid == front, "windows": own.map(\.fields)]
    }
    return ["ok": true, "apps": apps, "complete": all.count <= mostWindows]
}

/// A JPEG of one window, also while others cover it.
func captureWindow(_ window: AppWindow, action: [String: Any]) async throws -> [String: Any] {
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: false)
    guard let shared = content.windows.first(where: { $0.windowID == window.id }) else {
        throw Refusal.failed("This window can't be pictured now. It may be minimized.")
    }
    let filter = SCContentFilter(desktopIndependentWindow: shared)
    let size = CGSize(width: filter.contentRect.width * CGFloat(filter.pointPixelScale),
                      height: filter.contentRect.height * CGFloat(filter.pointPixelScale))
    guard size.width >= 1, size.height >= 1 else { throw Refusal.failed("This window has no size") }
    let bound = CGFloat(min(1568, max(320, action["width"] as? Int ?? 1568)))
    let ratio = min(1, bound / max(size.width, size.height))
    let config = SCStreamConfiguration()
    config.width = max(1, Int(size.width * ratio))
    config.height = max(1, Int(size.height * ratio))
    config.showsCursor = false
    config.ignoreShadowsSingleWindow = true
    let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
    let quality = min(0.8, max(0.25, Double(action["quality"] as? Int ?? 65) / 100))
    guard let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: quality]),
          jpeg.count <= 1_400_000 else { throw Refusal.failed("Picture too large") }
    return ["ok": true, "hash": Data(SHA256.hash(data: jpeg)).base64EncodedString(),
            "width": image.width, "height": image.height, "jpeg": jpeg.base64EncodedString()]
}

// MARK: What a window shows

/// How long an app has to answer one question, and when a read asks no more:
/// with the last answers awaited, well within the eight seconds after which
/// the broker gives up on this helper and sharing ends for everyone.
private let answerTime: Float = 1
private let readTime: TimeInterval = 4
/// The most elements looked at, how deep, and the most text told, in bytes.
private let mostVisited = 20_000
private let deepest = 80
private let mostText = 60_000

/// Elements that only hold others: told of when they have words of their own.
private let holders: Set<String> = ["Group", "SplitGroup", "ScrollArea", "LayoutArea", "Splitter", "ScrollBar", "Unknown"]

private typealias WindowOf = @convention(c) (AXUIElement, UnsafeMutablePointer<CGWindowID>) -> AXError
/// macOS names no public way from an accessibility window to its number. Where
/// this one is missing or refuses, the window is found by its place.
private let windowOf: WindowOf? = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "_AXUIElementGetWindow")
    .map { unsafeBitCast($0, to: WindowOf.self) }

/// What `element` says of itself, an entry for each name; nothing if it gave
/// no answer in time, or one that leaves something out for that reason.
private func attributes(_ element: AXUIElement, _ names: [String]) -> [Any?]? {
    AXUIElementSetMessagingTimeout(element, answerTime)
    var values: CFArray?
    guard AXUIElementCopyMultipleAttributeValues(element, names as CFArray, [], &values) == .success,
          let values = values as? [Any], values.count == names.count else { return nil }
    var told: [Any?] = []
    for value in values {
        let value = value as CFTypeRef
        guard CFGetTypeID(value) == AXValueGetTypeID(), AXValueGetType(value as! AXValue) == .axError else {
            told.append(value is NSNull ? nil : value)
            continue
        }
        // An attribute the element lacks comes back as an error in its place.
        var error = AXError.success
        AXValueGetValue(value as! AXValue, .axError, &error)
        if error == .cannotComplete { return nil }
        told.append(nil)
    }
    return told
}

private func rect(_ position: Any?, _ size: Any?) -> CGRect? {
    guard let position, let size, CFGetTypeID(position as CFTypeRef) == AXValueGetTypeID(),
          CFGetTypeID(size as CFTypeRef) == AXValueGetTypeID() else { return nil }
    var frame = CGRect.zero
    guard AXValueGetValue(position as! AXValue, .cgPoint, &frame.origin),
          AXValueGetValue(size as! AXValue, .cgSize, &frame.size) else { return nil }
    return frame
}

private func accessibility(of window: AppWindow, until: Date) throws -> AXUIElement {
    let app = AXUIElementCreateApplication(window.pid)
    AXUIElementSetMessagingTimeout(app, answerTime)
    // Electron says what its windows hold only once it is asked to. Others
    // don't know the attribute, and refuse it.
    AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    let slow = Refusal.failed("\(window.app) does not answer now. Try again, or take the window's picture instead.")
    guard let answers = attributes(app, [kAXWindowsAttribute, kAXMainWindowAttribute, kAXFocusedWindowAttribute]) else {
        throw slow
    }
    let listed = answers[0] as? [AXUIElement] ?? []
    let named = answers.dropFirst().compactMap { value -> AXUIElement? in
        guard let value, CFGetTypeID(value as CFTypeRef) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }
    var placed: [AXUIElement] = []
    for element in listed + named {
        guard Date() < until else { throw slow }
        AXUIElementSetMessagingTimeout(element, answerTime)
        var id: CGWindowID = 0
        if let windowOf, windowOf(element, &id) == .success {
            if id == window.id { return element }
            continue
        }
        // One that can't be placed might be a second fit: then none is certain.
        guard let place = attributes(element, [kAXPositionAttribute, kAXSizeAttribute]) else { throw slow }
        guard rect(place[0], place[1]) == window.frame, !placed.contains(where: { CFEqual($0, element) }) else { continue }
        placed.append(element)
    }
    // Two in one place could be mixed up: neither is read then.
    if placed.count == 1 { return placed[0] }
    throw Refusal.failed("\(window.app) does not say what this window holds. It may be on another desktop: take its picture instead.")
}

/// What `window` shows, as its app tells assistive software: roles, labels,
/// values and places. Waits for the app, so never on the main thread.
func readWindow(_ window: AppWindow, filter: ElementFilter) throws -> [String: Any] {
    let until = Date().addingTimeInterval(readTime)
    let root = try accessibility(of: window, until: until)
    let names = [kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute,
                 kAXValueAttribute, kAXPlaceholderValueAttribute, kAXPositionAttribute, kAXSizeAttribute,
                 kAXEnabledAttribute, kAXFocusedAttribute, kAXSelectedAttribute, kAXChildrenAttribute]
    var found: [[String: Any]] = []
    var stack = [(root, 0)]
    var visited = 0, text = 0
    var complete = true
    while let (element, depth) = stack.popLast() {
        guard found.count < filter.limit, text < mostText, visited < mostVisited, Date() < until else {
            complete = false
            break
        }
        visited += 1
        guard let told = attributes(element, names) else {
            // What it holds is missing from the answer.
            complete = false
            continue
        }
        let role = (told[0] as? String ?? "Unknown").replacingOccurrences(of: "AX", with: "", options: .anchored)
        let secret = told[1] as? String == kAXSecureTextFieldSubrole
        let frame = rect(told[6], told[7])
        // What is scrolled away or has no size is not shown, nor is what it holds.
        let shown = frame.map { $0.isEmpty || $0.intersects(window.frame) } ?? true
        guard shown else { continue }
        if !secret, let children = told[11] as? [AXUIElement], !children.isEmpty {
            if depth < deepest { stack.append(contentsOf: children.reversed().map { ($0, depth + 1) }) }
            else { complete = false }
        }
        guard depth > 0 else { continue }

        let label = AppRules.shown(told[2] as? String, limit: 300) ?? AppRules.shown(told[3] as? String, limit: 300)
            ?? AppRules.shown(told[5] as? String, limit: 300)
        // Never what a password field holds, not even how long it is.
        let value = secret ? nil : AppRules.shown((told[4] as? String) ?? (told[4] as? NSNumber)?.stringValue, limit: 2000)
        if holders.contains(role), label == nil, value == nil { continue }
        guard filter.keeps(role: role, texts: [label, value]) else { continue }
        var states: [String] = []
        if told[8] as? Bool == false { states.append("disabled") }
        if told[9] as? Bool == true { states.append("focused") }
        if told[10] as? Bool == true { states.append("selected") }
        if secret { states.append("password") }
        var fields: [String: Any] = ["role": role]
        fields["label"] = label
        if value != label { fields["value"] = value }
        // From the window's own corner, in points.
        fields["frame"] = frame.map { numbers($0.offsetBy(dx: -window.frame.minX, dy: -window.frame.minY)) }
        if !states.isEmpty { fields["states"] = states }
        text += 80 + (label?.utf8.count ?? 0) + (value?.utf8.count ?? 0)
        found.append(fields)
    }
    return ["ok": true, "app": window.app, "title": window.title, "elements": found, "complete": complete]
}
