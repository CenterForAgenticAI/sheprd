import SwiftUI

/// A button on a banner or a toast: its verb and what it does.
struct SurfaceAction {
    let label: String
    let perform: () -> Void
}

/// An offer, a notice, or a tip in a list: a tile with its glyph, a title,
/// a sentence (left out when empty), up to two actions, and a way to put
/// it away. Its `tint` says what kind: the accent for offers, orange for
/// warnings, red for critical notices, green for good news.
struct BannerCard: View {
    let symbol: String
    var tint: Color = .accentColor
    let title: String
    let message: String
    var primary: SurfaceAction?
    var secondary: SurfaceAction?
    var dismiss: (() -> Void)?

    @ScaledMetric(relativeTo: .body) private var tile = Tokens.Size.agentIconLarge

    var body: some View {
        VStack(alignment: .trailing, spacing: Tokens.Space.l) {
            HStack(alignment: .top, spacing: Tokens.Space.l) {
                GlyphTile(symbol: symbol, color: tint, side: tile)
                VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                    Text(title).font(.headline)
                    if !message.isEmpty {
                        Text(message).font(.subheadline).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let dismiss {
                    Button(action: dismiss) {
                        Image(systemName: "xmark")
                            .font(.system(size: Tokens.Icon.xs, weight: .bold))
                            .foregroundStyle(.secondary)
                            .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .padding(-Tokens.Space.l)
                    .accessibilityLabel("Dismiss")
                }
            }
            if primary != nil || secondary != nil {
                HStack(spacing: Tokens.Space.m) {
                    if let secondary {
                        Button(secondary.label, action: secondary.perform).buttonKind(.secondary)
                    }
                    if let primary {
                        Button(primary.label, action: primary.perform).buttonKind(.prominent).tint(tint)
                    }
                }
            }
        }
        .padding(Tokens.Space.xl)
        .background(tint.opacity(Tokens.Opacity.bannerFill), in: .rect(cornerRadius: Tokens.Radius.lg))
        .overlay(RoundedRectangle(cornerRadius: Tokens.Radius.lg).strokeBorder(tint.opacity(Tokens.Opacity.bannerBorder)))
        .accessibilityElement(children: .contain)
    }
}

/// A capsule that says what is happening, floating above the tab bar: a
/// spinner or a state glyph, a title, a detail line, and at most one
/// action. Every action that takes a while shows one at once, then its
/// step and how long it has run.
struct ToastCapsule<Detail: View>: View {
    enum Lead {
        case progress
        case symbol(String, Color)
    }

    let lead: Lead?
    let title: String
    var action: SurfaceAction?
    /// What a tap on the capsule does, such as putting it away.
    var tap: (() -> Void)?
    /// What VoiceOver's Close does; `tap` when not given.
    var close: (() -> Void)?
    let detail: Detail

    @ScaledMetric(relativeTo: .subheadline) private var glyph = Tokens.Icon.md

    init(
        lead: Lead?, title: String, action: SurfaceAction? = nil,
        tap: (() -> Void)? = nil, close: (() -> Void)? = nil,
        @ViewBuilder detail: () -> Detail
    ) {
        self.lead = lead
        self.title = title
        self.action = action
        self.tap = tap
        self.close = close
        self.detail = detail()
    }

    var body: some View {
        HStack(spacing: Tokens.Space.l) {
            switch lead {
            case .progress:
                ProgressView().controlSize(.small).frame(width: glyph)
            case let .symbol(name, color):
                Image(systemName: name).font(.system(size: glyph, weight: .semibold)).foregroundStyle(color)
                    .frame(width: glyph)
            case nil:
                EmptyView()
            }
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.subheadline.weight(.medium)).lineLimit(1).truncationMode(.middle)
                detail.font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
            if let action {
                Spacer(minLength: Tokens.Space.m)
                Button(action.label, action: action.perform).buttonKind(.secondary).controlSize(.small)
            }
        }
        .padding(.horizontal, Tokens.Space.xl).padding(.vertical, Tokens.Space.m)
        .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS, alignment: .leading)
        .glassEffect(.regular, in: .capsule)
        // The whole capsule takes the tap; a button inside keeps its own.
        .contentShape(.capsule)
        .onTapGesture { tap?() }
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: "Close") { (close ?? tap)?() }
    }
}

extension ToastCapsule where Detail == EmptyView {
    init(lead: Lead?, title: String, action: SurfaceAction? = nil, tap: (() -> Void)? = nil, close: (() -> Void)? = nil) {
        self.init(lead: lead, title: title, action: action, tap: tap, close: close) { EmptyView() }
    }
}

/// What a screen shows with nothing in it: a glyph, a title, one sentence
/// saying how to fill it, and up to two actions. Plain, on the screen's
/// own background, as the system draws it.
struct EmptyState: View {
    let symbol: String
    let title: String
    let message: String
    var primary: SurfaceAction?
    var secondary: SurfaceAction?

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            Text(message)
        } actions: {
            if let primary {
                Button(primary.label, action: primary.perform).buttonKind(.prominent)
            }
            if let secondary {
                Button(secondary.label, action: secondary.perform).buttonKind(.quiet)
            }
        }
    }
}
