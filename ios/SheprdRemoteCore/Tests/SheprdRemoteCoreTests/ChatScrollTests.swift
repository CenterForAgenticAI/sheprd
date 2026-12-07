import CoreGraphics
@testable import SheprdRemoteCore
import Testing

struct ChatScrollTests {
    private func pastEnd(_ offset: CGFloat, content: CGFloat = 5000) -> Bool {
        ChatScroll.pastEnd(offset: offset, contentHeight: content, containerHeight: 800, insetTop: 120, insetBottom: 200)
    }

    @Test func atTheLatestIsNotPastTheEnd() {
        #expect(!pastEnd(4400))
        #expect(!pastEnd(4401))
    }

    @Test func scrolledUpIsNotPastTheEnd() {
        #expect(!pastEnd(1200))
        #expect(!pastEnd(-120))
    }

    @Test func contentShrunkUnderTheOffsetIsPastTheEnd() {
        #expect(pastEnd(4400, content: 3000))
    }

    @Test func shortContentRestsAtItsTop() {
        #expect(!pastEnd(-120, content: 300))
        #expect(pastEnd(40, content: 300))
    }

    @Test func topBarsHideOnScrollUpAndShowOnScrollDownOrBottom() {
        var bars = ChatScroll.TopBars()
        func feed(_ offset: CGFloat, insetTop: CGFloat = 120, scrolling: Bool = true, content: CGFloat = 5000) {
            bars.update(
                offset: offset,
                contentHeight: content,
                containerHeight: 800,
                insetTop: insetTop,
                insetBottom: 200,
                userScrolling: scrolling
            )
        }

        // Starts visible at the bottom (maxOffset = 4400).
        feed(4400, scrolling: false)
        #expect(!bars.hidden)

        // Small jitter below threshold stays visible.
        feed(4390)
        feed(4375)
        #expect(!bars.hidden)

        // Scrolling up past threshold hides the top pills.
        feed(4350)
        #expect(bars.hidden)

        // Bar collapsing shifts insetTop without bouncing them back open.
        feed(4350, insetTop: 20)
        #expect(bars.hidden)

        // Continuing to scroll up and releasing keeps them hidden.
        feed(3000, insetTop: 20)
        feed(2800, insetTop: 20, scrolling: false)
        #expect(bars.hidden)

        // Scrolling back down past threshold shows them again.
        feed(2800, insetTop: 20)
        feed(2835, insetTop: 20)
        #expect(!bars.hidden)

        // Hiding again, then jumping back to bottom reveals them.
        feed(2780, insetTop: 20)
        #expect(bars.hidden)
        feed(4400, insetTop: 20, scrolling: false)
        #expect(!bars.hidden)
    }

    @Test func topBarsIgnoreBottomRubberBandAndShortContent() {
        var bars = ChatScroll.TopBars()
        // Rubber-band pull past the bottom and snap-back stays visible.
        bars.update(offset: 4400, contentHeight: 5000, containerHeight: 800, insetTop: 120, insetBottom: 200, userScrolling: true)
        bars.update(offset: 4520, contentHeight: 5000, containerHeight: 800, insetTop: 120, insetBottom: 200, userScrolling: true)
        bars.update(offset: 4400, contentHeight: 5000, containerHeight: 800, insetTop: 120, insetBottom: 200, userScrolling: true)
        #expect(!bars.hidden)

        // Short content never hides the top pills.
        bars.update(offset: -120, contentHeight: 300, containerHeight: 800, insetTop: 120, insetBottom: 200, userScrolling: true)
        bars.update(offset: -200, contentHeight: 300, containerHeight: 800, insetTop: 120, insetBottom: 200, userScrolling: true)
        #expect(!bars.hidden)
    }
}
