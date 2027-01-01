import SwiftUI

/// A thin bar for how far an upload or a send has come.
struct ThinProgress: View {
    let value: Double

    var body: some View {
        ProgressView(value: min(max(value, 0), 1))
            .progressViewStyle(.linear)
            .scaleEffect(y: 0.6, anchor: .center)
            .animation(.easeOut(duration: 0.25), value: value)
    }
}
