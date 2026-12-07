import CoreGraphics

/// Where a chat's scroll view rests against the end of its content.
public enum ChatScroll {
    /// Whether the offset lies past the furthest the content scrolls, as
    /// when the content shrank under a resting offset. A screen there shows
    /// nothing until a drag, so the chat snaps back to the latest.
    public static func pastEnd(
        offset: CGFloat,
        contentHeight: CGFloat,
        containerHeight: CGFloat,
        insetTop: CGFloat,
        insetBottom: CGFloat
    ) -> Bool {
        let end = contentHeight + insetBottom - containerHeight
        // Content shorter than the screen rests at its top.
        return offset > max(end, -insetTop) + 1
    }

    /// Tracks whether the chat's top floating pills (the session title ribbon
    /// and the pinned prompt) hide while scrolling up through the conversation
    /// to leave more room for reading, and reappear when scrolling back down
    /// or returning to the latest message.
    public struct TopBars: Equatable, Sendable {
        public private(set) var hidden = false
        private var anchor: CGFloat?
        private var lastInsetTop: CGFloat?

        public static let hideThreshold: CGFloat = 28
        public static let showThreshold: CGFloat = 28

        public init() {}

        public mutating func show() {
            hidden = false
            anchor = nil
        }

        public mutating func update(
            offset: CGFloat,
            contentHeight: CGFloat,
            containerHeight: CGFloat,
            insetTop: CGFloat,
            insetBottom: CGFloat,
            userScrolling: Bool
        ) {
            let minOffset = -insetTop
            let maxOffset = max(minOffset, contentHeight + insetBottom - containerHeight)
            guard maxOffset - minOffset > 1 else {
                hidden = false
                anchor = nil
                lastInsetTop = insetTop
                return
            }

            let clamped = min(max(offset, minOffset), maxOffset)
            let atBottom = offset >= maxOffset - 8

            // Absorb inset shifts caused by the top pills animating in or out.
            if let previous = lastInsetTop, abs(insetTop - previous) > 0.5 {
                lastInsetTop = insetTop
                anchor = userScrolling ? clamped : nil
                if atBottom { hidden = false }
                return
            }
            lastInsetTop = insetTop

            if atBottom {
                hidden = false
                anchor = userScrolling ? clamped : nil
                return
            }

            guard userScrolling else {
                anchor = nil
                return
            }

            guard let currentAnchor = anchor else {
                anchor = clamped
                return
            }

            if !hidden {
                if clamped > currentAnchor {
                    anchor = clamped
                } else if currentAnchor - clamped >= Self.hideThreshold {
                    hidden = true
                    anchor = clamped
                }
            } else {
                if clamped < currentAnchor {
                    anchor = clamped
                } else if clamped - currentAnchor >= Self.showThreshold {
                    hidden = false
                    anchor = clamped
                }
            }
        }
    }
}
