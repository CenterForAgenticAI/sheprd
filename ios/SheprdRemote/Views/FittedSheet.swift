import SwiftUI

/// The height a bottom sheet needs for what it shows: its scrolling content
/// plus the bar pinned under it. A short request then opens just tall
/// enough, with no empty half screen between it and its answers; a long one
/// is capped by the system and scrolls.
struct SheetFit {
    var content: CGFloat = 0
    var bar: CGFloat = 0

    /// Before the first measurement, half the screen as before.
    var detent: PresentationDetent {
        content + bar > 0 ? .height(content + bar) : .medium
    }
}

extension View {
    /// Reports this view's height, unless `frozen`: an opened sheet keeps
    /// the closed height it returns to.
    func measuring(_ height: Binding<CGFloat>, frozen: Bool = false) -> some View {
        onGeometryChange(for: CGFloat.self) { $0.size.height } action: { now in
            if !frozen { height.wrappedValue = now }
        }
    }
}
