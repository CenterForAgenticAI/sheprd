import SheprdFleetLog
import SwiftUI

extension Announcement.Message.Level {
    /// Each level has its own glyph as well as its color, so it never
    /// reads by color alone.
    var symbol: String {
        switch self {
        case .info: "info.circle.fill"
        case .warning: "exclamationmark.triangle.fill"
        case .critical: "exclamationmark.octagon.fill"
        }
    }

    var tint: Color {
        switch self {
        case .info: .accentColor
        case .warning: .orange
        case .critical: .red
        }
    }

    /// What VoiceOver says for the level.
    var spoken: String {
        switch self {
        case .info: String(localized: "Announcement")
        case .warning: String(localized: "Warning")
        case .critical: String(localized: "Critical")
        }
    }
}

/// The maintainer's message at the top of Home (`Announcements`): its
/// level's glyph and tint, title, body, its link as the one action, and a
/// close button.
struct AnnouncementBanner: View {
    let message: Announcement.Message
    var open: (URL) -> Void
    var close: () -> Void

    var body: some View {
        let link = message.link.flatMap { link in URL(string: link.url).map { (link.label, $0) } }
        BannerCard(
            symbol: message.level.symbol, tint: message.level.tint, title: message.title, message: message.body,
            primary: link.map { label, url in SurfaceAction(label: label) { open(url) } },
            dismiss: close
        )
        .accessibilityLabel(message.level.spoken)
    }
}

/// Says the message was closed, with Undo to bring it back. It stays until
/// tapped or undone, as a toast offering an action does.
struct AnnouncementToast: View {
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let announcements = model.announcements
        let closed = announcements.closed
        Group {
            if let closed {
                ToastCapsule(
                    lead: .symbol(closed.level.symbol, closed.level.tint), title: String(localized: "Announcement closed"),
                    action: SurfaceAction(label: String(localized: "Undo")) {
                        withAnimation(reduceMotion ? nil : .spring(duration: Tokens.Motion.arrive)) { announcements.undo() }
                    },
                    tap: { announcements.forgetClosed() }
                ) { Text(closed.title) }
                    .padding(.horizontal, Tokens.Space.xl).padding(.bottom, Tokens.Space.m)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(reduceMotion ? nil : .spring(duration: Tokens.Motion.arrive), value: closed)
    }
}
