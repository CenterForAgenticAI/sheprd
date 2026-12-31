import Darwin
import Foundation
import os
import QuartzCore
import SheprdRemoteCore
import SheprdTerminal
import UIKit

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "term-renderer")

/// Gathers the spike's measurements (`TermMeasurements`) while its switch in
/// Settings › Labs › Measurements is on, from every terminal the phone
/// shows; off, each call here is a lock and a check. Nothing is saved, and
/// nothing about a terminal but counts and times is kept.
///
/// Safe from any thread: the live socket, the main thread, and Metal's
/// presentation callbacks all report here.
final class TermRecorder: @unchecked Sendable {
    static let shared = TermRecorder()

    private let lock = NSLock()
    private var current: TermMeasurements?
    private var recording = false
    /// Terminals open now, counted always, so a recording that starts with
    /// one open knows.
    private var open: [TermMeasurements.Path: Int] = [:]
    /// How each open terminal is followed, once for each view of it, the
    /// latest last: its keys count there.
    private var paths: [String: [TermMeasurements.Path]] = [:]

    var isRecording: Bool { lock.withLock { recording } }

    private func record(_ change: (inout TermMeasurements) -> Void) {
        lock.withLock {
            guard recording, var measurements = current else { return }
            // Moved out while it changes, so nothing is copied.
            current = nil
            change(&measurements)
            current = measurements
        }
    }

    /// Starts afresh, or stops and keeps what there is to read and copy.
    @MainActor
    func record(_ on: Bool) {
        guard isRecording != on else { return }
        let now = CACurrentMediaTime()
        lock.withLock {
            if on {
                current = TermMeasurements(started: now, open: open)
            } else {
                stopped = now
            }
            recording = on
        }
        sampler?.cancel()
        sampler = on ? sampleMemory() : nil
        memoryTest?.task.cancel()
        memoryTest = nil
        TermScreenWatch.shared.follow()
        if !on { logSummary() }
    }

    /// Counts and times only, as `summary` holds.
    func logSummary() {
        if let summary { log.info("\(summary, privacy: .public)") }
    }

    private var stopped: Double?

    /// The measurements as text to copy; nil before any recording.
    var summary: String? {
        lock.withLock {
            let time = recording ? CACurrentMediaTime() : stopped ?? CACurrentMediaTime()
            return current?.summary(at: time, header: Self.header)
        }
    }

    private static var header: [String] {
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? "?"
        let build = info?["CFBundleVersion"] as? String ?? "?"
        var system = utsname()
        uname(&system)
        let hardware = withUnsafeBytes(of: &system.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        #if DEBUG
        let configuration = "debug build, slower than a release"
        #else
        let configuration = "release build"
        #endif
        let version3 = ProcessInfo.processInfo.operatingSystemVersion
        let low = ProcessInfo.processInfo.isLowPowerModeEnabled ? ", Low Power Mode on" : ""
        return ["App \(version) (\(build)), \(configuration)",
                "\(hardware), iOS \(version3.majorVersion).\(version3.minorVersion).\(version3.patchVersion)\(low)"]
    }

    // MARK: Reports

    @MainActor
    func opened(_ path: TermMeasurements.Path, _ key: PaneKey? = nil) {
        lock.withLock {
            open[path, default: 0] += 1
            if let key { paths[Self.name(key), default: []].append(path) }
        }
        record { $0.opened(path, at: CACurrentMediaTime()) }
        TermScreenWatch.shared.follow()
    }

    @MainActor
    func closed(_ path: TermMeasurements.Path, _ key: PaneKey? = nil) {
        lock.withLock {
            open[path] = max(0, (open[path] ?? 0) - 1)
            guard let name = key.map(Self.name), var views = paths[name],
                  let index = views.lastIndex(of: path) else { return }
            views.remove(at: index)
            paths[name] = views.isEmpty ? nil : views
        }
        record { $0.closed(path, at: CACurrentMediaTime()) }
        TermScreenWatch.shared.follow()
    }

    /// How many terminals it can tell apart now.
    var followed: Int { lock.withLock { paths.count } }

    func isOpen(_ path: TermMeasurements.Path) -> Bool { lock.withLock { (open[path] ?? 0) > 0 } }

    func refreshed(_ path: TermMeasurements.Path, interval: Double, missed: Int, afterDraw: Bool = false) {
        record { $0.refreshed(path, interval: interval, missed: missed, afterDraw: afterDraw) }
    }

    func drew(_ path: TermMeasurements.Path, work: Double, wait: Double) {
        record { $0.drew(path, work: work, wait: wait) }
    }

    func skipped(_ path: TermMeasurements.Path) { record { $0.skipped(path) } }

    func showed(_ path: TermMeasurements.Path, apart milliseconds: Double) {
        record { $0.showed(path, apart: milliseconds) }
    }

    func echoed(_ path: TermMeasurements.Path, after milliseconds: Double) {
        record { $0.echoed(path, after: milliseconds) }
    }

    /// A live message came in, `bytes` long on the socket.
    func received(_ event: LiveEvent?, bytes: Int) {
        switch event {
        case .termBytes: record { $0.received(.bytes, bytes: bytes) }
        case .termScreen: record { $0.received(.screen, bytes: bytes) }
        default: break
        }
    }

    /// Something was typed into `key`'s terminal: only when, never what.
    func pressed(in key: PaneKey) {
        let name = Self.name(key)
        guard let path = lock.withLock({ paths[name]?.last }) else { return }
        record { $0.pressed(path, in: name, at: CACurrentMediaTime()) }
    }

    /// When the key `pane` has yet to echo was pressed; nil without one.
    func waiting(in pane: String) -> Double? {
        lock.withLock { recording ? current?.waiting(in: pane, at: CACurrentMediaTime()) : nil }
    }

    func answered(_ path: TermMeasurements.Path, in pane: String) -> Double? {
        var pressed: Double?
        record { pressed = $0.answered(path, in: pane, at: CACurrentMediaTime()) }
        return pressed
    }

    /// Tells terminals apart while recording; never shown.
    static func name(_ key: PaneKey) -> String { "\(key.device)/\(key.pane)" }

    // MARK: Memory

    @MainActor private var sampler: Task<Void, Never>?
    @MainActor private var memoryTest: (id: UUID, task: Task<Void, Never>)?

    /// Register synchronously with the current recording. Another window
    /// can stop it and start a new test while this one is suspended.
    @MainActor
    func startMemoryTest(_ measure: @escaping @MainActor () async -> TermMemoryTest.Result) -> Task<Void, Never>? {
        guard isRecording else { return nil }
        if let memoryTest { return memoryTest.task }
        let id = UUID()
        let task = Task { @MainActor [weak self] in
            guard self?.memoryTest?.id == id else { return }
            let result = await measure()
            guard let self, memoryTest?.id == id else { return }
            memoryTest = nil
            guard !Task.isCancelled else { return }
            record { measurements in
                measurements.chatPayload(count: result.chats, text: result.text, images: result.images)
                for pane in result.panes { measurements.panes(pane.count, each: pane.each) }
            }
        }
        memoryTest = (id, task)
        return task
    }

    /// Neither heap enumeration nor the kernel query should hold the
    /// recorder lock or delay a display callback on the main thread.
    private func sampleMemory() -> Task<Void, Never> {
        Task.detached(priority: .utility) { [weak self] in
            while !Task.isCancelled, self != nil {
                if let info = Self.vmInfo {
                    var heap = malloc_statistics_t()
                    malloc_zone_statistics(nil, &heap)
                    let sample = TermMeasurements.Memory(
                        footprint: Int(info.phys_footprint), heap: Int(heap.size_in_use),
                        graphics: Int(info.ledger_tag_graphics_footprint + info.ledger_tag_graphics_footprint_compressed),
                        media: Int(info.ledger_tag_media_footprint + info.ledger_tag_media_footprint_compressed),
                        compressed: Int(info.compressed)
                    )
                    self?.record { if !Task.isCancelled { $0.memory(sample) } }
                }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    /// What iOS counts against the app's memory limit, in bytes.
    static var footprint: Int? { vmInfo.map { Int($0.phys_footprint) } }

    private static var vmInfo: task_vm_info_data_t? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return result == KERN_SUCCESS ? info : nil
    }
}

/// When a renderer's frames reached the display, from Metal.
final class TermPresentedFrames: @unchecked Sendable {
    private let lock = NSLock()
    private var last: Double?

    /// Times the next frame: since the one before it when it `follows` that
    /// on the very next refresh, and since the key press it echoes.
    func frame(path: TermMeasurements.Path, pressed: Double?, follows: Bool) -> @Sendable (CFTimeInterval) -> Void {
        { [self] presented in
            // Zero for a frame that never showed.
            guard presented > 0 else { return lock.withLock { last = nil } }
            let before = lock.withLock {
                defer { last = presented }
                return last
            }
            if follows, let before, presented > before { TermRecorder.shared.showed(path, apart: (presented - before) * 1000) }
            if let pressed { TermRecorder.shared.echoed(path, after: (presented - pressed) * 1000) }
        }
    }
}

/// Times the current view (`term_screen`), the baseline: SwiftUI draws it and
/// does not say when, so a display link counts the refreshes the main thread
/// missed while one is open, and a screen counts as shown at the end of the
/// refresh after the one that took it.
@MainActor
final class TermScreenWatch: NSObject {
    static let shared = TermScreenWatch()
    private var link: CADisplayLink?
    private var stats = TermFrameStats()
    /// Key presses echoed by a screen not on the display yet.
    private var waiting: [Double] = []

    override init() {
        super.init()
        // There may be no inactive tick between suspension and re-entry.
        NotificationCenter.default.addObserver(self, selector: #selector(resumed),
                                               name: UIApplication.didBecomeActiveNotification, object: nil)
    }

    @objc private func resumed() { stats.resumed() }

    /// Runs only while recording with the current view open.
    func follow() {
        let wanted = TermRecorder.shared.isRecording && TermRecorder.shared.isOpen(.screen)
        guard wanted != (link != nil) else { return }
        guard wanted else {
            link?.invalidate()
            link = nil
            waiting = []
            return
        }
        stats = TermFrameStats()
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    /// `key`'s view took a new screen and draws it in this turn.
    func changed(_ key: PaneKey) {
        guard link != nil, let pressed = TermRecorder.shared.answered(.screen, in: TermRecorder.name(key)) else { return }
        waiting.append(pressed)
    }

    @objc private func tick(_ link: CADisplayLink) {
        // In the background the link stops; what follows is not a miss.
        guard UIApplication.shared.applicationState == .active else { return stats.resumed() }
        let interval = link.targetTimestamp - link.timestamp
        let missed = stats.tick(at: link.timestamp, interval: interval)
        TermRecorder.shared.refreshed(.screen, interval: interval, missed: missed)
        for pressed in waiting { TermRecorder.shared.echoed(.screen, after: (link.targetTimestamp - pressed) * 1000) }
        waiting = []
    }
}
