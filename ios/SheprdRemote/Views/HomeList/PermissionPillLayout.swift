import SwiftUI

/// Home and the SwiftUI answer card keep the agent's order and wording.
/// Prefer a single row, then pairs. Give an oversized choice its own row
/// and measure it again at the available width so its label can wrap.
struct PermissionPillLayout: Layout {
    static func frames(ideal: [CGSize], width: CGFloat, wrappedHeight: (Int) -> CGFloat) -> [CGRect] {
        let gap = Tokens.Space.m
        let natural = ideal.reduce(CGFloat.zero) { $0 + $1.width } + gap * CGFloat(max(0, ideal.count - 1))
        let height = ideal.map(\.height).max() ?? 0
        if natural <= width {
            var x: CGFloat = 0
            return ideal.map { size in
                defer { x += size.width + gap }
                return CGRect(x: x, y: 0, width: size.width, height: height)
            }
        }

        var frames: [CGRect] = []
        let available = width - gap
        var column = floor(available / 2)
        var y: CGFloat = 0
        while frames.count < ideal.count {
            let index = frames.count
            let first = ideal[index].width
            if index + 1 < ideal.count, first + ideal[index + 1].width <= available {
                // Align pairs when possible, yielding space to longer labels.
                column = max(first, min(column, available - ideal[index + 1].width))
                frames.append(CGRect(x: 0, y: y, width: column, height: height))
                frames.append(CGRect(x: column + gap, y: y, width: available - column, height: height))
                y += height + gap
                continue
            }
            let rowHeight = first > width ? wrappedHeight(index) : height
            frames.append(CGRect(x: 0, y: y, width: width, height: rowHeight))
            y += rowHeight + gap
        }
        return frames
    }

    private func frames(_ proposal: ProposedViewSize, _ subviews: Subviews) -> [CGRect] {
        let ideal = subviews.map { $0.sizeThatFits(.unspecified) }
        return Self.frames(ideal: ideal, width: proposal.width ?? .infinity) { index in
            subviews[index].sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)).height
        }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rects = frames(proposal, subviews)
        return CGSize(width: rects.map(\.maxX).max() ?? 0, height: rects.last?.maxY ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, rect) in zip(subviews, frames(proposal, subviews)) {
            view.place(at: CGPoint(x: bounds.minX + rect.minX, y: bounds.minY + rect.minY),
                       proposal: ProposedViewSize(rect.size))
        }
    }
}
