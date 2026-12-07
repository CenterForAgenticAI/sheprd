import Observation
import QuartzCore
import UIKit

/// Keeps a UIKit list in step with the model, as `HomeListController`
/// does, for any screen's table: it reads the model under observation,
/// reads it again once a burst of changes is over, and holds every change
/// back while the list scrolls, so no frame waits on it and nothing moves
/// under the person's finger.
///
/// Its list must never read the model inside a SwiftUI update: SwiftUI
/// watches what its update reads, and would then update the list, and push
/// its traits through every cell, on each of the model's changes. `read`
/// runs on the next turn, or from UIKit's own callbacks.
@MainActor
final class ModelFollower {
    /// Reads the model and shows it; what it reads is watched.
    var read: () -> Void = {}
    /// Whether the list moves now.
    var isScrolling: () -> Bool = { false }
    /// The model changed while the list moved; read it at rest.
    private(set) var stale = false
    /// Paused while the screen is off-screen (inactive tab or pushed over),
    /// so off-screen lists do zero CPU/diffing work during live fleet updates.
    private(set) var paused = false
    private var queued = false
    private var lastScrolled: CFTimeInterval = 0
    /// How long the list stays still before it counts as at rest.
    private static let restAfter: CFTimeInterval = 0.15

    /// Stops observing and updating while the controller is off-screen.
    func pause() {
        paused = true
        queued = false
        stale = false
    }

    /// Resumes observing and reads the latest model state immediately.
    func resume() {
        paused = false
        refresh()
    }

    /// Follows `table`: it counts as moving while a finger or a fling
    /// moves it, and for a moment after any other scroll.
    func follow(_ table: UIScrollView) {
        isScrolling = { [weak table, unowned self] in
            guard let table else { return false }
            return table.isTracking || table.isDragging || table.isDecelerating
                || CACurrentMediaTime() - lastScrolled < Self.restAfter
        }
    }

    /// Reads the model now and watches what it read.
    func refresh() {
        guard !paused else { return }
        queued = false
        stale = false
        withObservationTracking { read() } onChange: { [weak self] in
            Task { @MainActor in self?.changed() }
        }
    }

    /// Something read changed: read again once this burst is over, or
    /// once the list comes to rest.
    func changed() {
        guard !paused else { return }
        if isScrolling() {
            if !stale { settleSoon() }
            stale = true
            return
        }
        guard !queued else { return }
        queued = true
        Task { @MainActor in
            guard queued, !paused else { return }
            refresh()
        }
    }

    /// The list moved; call from `scrollViewDidScroll`.
    func scrolled() {
        lastScrolled = CACurrentMediaTime()
    }

    private func settleSoon() {
        Task { @MainActor in
            while stale, !paused {
                try? await Task.sleep(for: .milliseconds(200))
                if paused { return }
                if !isScrolling() {
                    if stale { refresh() }
                    return
                }
            }
        }
    }
}

extension UIViewController {
    /// Tells the navigation and tab bars `scrollView` is what scrolls under
    /// them, as a SwiftUI list would, so they blur its edge and the tab bar
    /// can shrink.
    func claimBars(for scrollView: UIScrollView) {
        var ancestor = parent
        while let controller = ancestor, !(controller is UINavigationController) {
            controller.setContentScrollView(scrollView, for: [.top, .bottom])
            ancestor = controller.parent
        }
    }
}
