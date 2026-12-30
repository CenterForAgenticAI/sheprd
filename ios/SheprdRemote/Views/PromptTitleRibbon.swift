import SheprdRemoteCore
import SwiftUI

/// The title ribbon of a chat with prompts to show: its first prompt, or its
/// own name. It stays one line over the model line however the chat scrolls;
/// a tap opens it into a panel with the whole first and latest prompts, a way
/// back to each, the session, and the star.
struct PromptTitleRibbon: View {
    /// Lines of the prompt the panel shows; "Go to prompt" has the rest.
    static let promptLines = 12
    /// Lines of each prompt while the panel shows two.
    static let pairLines = 8

    /// How the panel opens and closes: unfolding in, folding out faster.
    static func motion(opening: Bool, reduceMotion: Bool) -> Animation {
        let duration = opening ? Tokens.Motion.quick : Tokens.Motion.leave
        return reduceMotion ? .easeOut(duration: duration) : .timingCurve(opening ? Tokens.Easing.enter : Tokens.Easing.exit, duration: duration)
    }

    let title: String
    /// Whether `title` is the chat's first prompt, which the line under it says.
    var namesFirst = false
    let subtitle: String
    /// What the agent acts as; nil where roles are off or not kept.
    var role: RibbonRole? = nil
    /// The latest prompt, whole.
    let prompt: String
    /// The first prompt, whole, unless it is also the latest.
    var first: String?
    let open: Bool
    /// Whether the chat is a favorite; nil when it cannot be one.
    let favorite: Bool?
    let toggle: () -> Void
    let reveal: () -> Void
    /// Goes to the first prompt; nil while its row is not loaded.
    var revealFirst: (() -> Void)?
    /// Opens the session's settings; nil leaves the model line as plain text.
    let openSession: (() -> Void)?
    let toggleFavorite: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            if open {
                // Scrolls only when large text or a short window needs it.
                ViewThatFits(in: .vertical) {
                    panel
                    ScrollView { panel }
                }
                .transition(.opacity)
            }
        }
        .clipShape(.rect(cornerRadius: 18))
        .chatBarGlass(.rect(cornerRadius: 18))
        .frame(maxWidth: ChatDocument.readableWidth + 40)
        .padding(.horizontal, 14)
        .padding(.top, 4)
        .padding(.bottom, 2)
    }

    private var caption: String {
        [namesFirst ? String(localized: "First prompt") : "", subtitle].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private var header: some View {
        HStack(spacing: 0) {
            if let role { RibbonRoleBadge(held: role).padding(.leading, 14) }
            titleButton
        }
    }

    private var titleButton: some View {
        Button(action: toggle) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                    // Open, the panel's session row says it.
                    if !open { RibbonSubtitle(held: role, subtitle: caption) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.down")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .rotationEffect(.degrees(open ? 180 : 0))
            }
            .padding(.leading, role == nil ? 14 : 10)
            .padding(.trailing, 14)
            .padding(.vertical, 8)
            .frame(minHeight: Tokens.Size.tapTargetIOS)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("chat-prompt-title")
        .accessibilityLabel(ChatTitleRibbon.sessionLabel(title: title, subtitle: RibbonSubtitle.words(role, caption), fallback: title))
        .accessibilityValue(open ? String(localized: "Expanded") : String(localized: "Collapsed"))
        .accessibilityHint(open ? "Hides the prompt" : "Shows the whole prompt")
    }

    private var panel: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let first {
                heading("First prompt")
                box(first, lines: Self.pairLines, fill: AnyShapeStyle(.fill.tertiary))
                    .accessibilityLabel("Your first prompt: \(first)")
                    .accessibilityIdentifier("chat-first-prompt")
                if let revealFirst {
                    row(String(localized: "Go to first prompt"), symbol: "flag", id: "chat-first-prompt-reveal", action: revealFirst)
                }
                heading("Latest prompt")
            }
            box(prompt, lines: first == nil ? Self.promptLines : Self.pairLines, fill: AnyShapeStyle(.tint.opacity(0.18)))
                .accessibilityLabel("Your prompt: \(prompt)")
            row(
                first == nil ? String(localized: "Go to prompt") : String(localized: "Go to latest prompt"),
                symbol: "arrow.up", id: "chat-prompt-reveal", action: reveal
            )
            if !subtitle.isEmpty {
                row(subtitle, symbol: "slider.horizontal.3", id: "chat-session-title", action: openSession)
                    .accessibilityHint(openSession == nil ? "" : "Shows the session's settings")
            }
            if let favorite {
                Button(action: toggleFavorite) {
                    rowLabel(favorite ? "Remove from Favorites" : "Add to Favorites") {
                        FavoriteStarIcon(favorite: favorite)
                    }
                }
                .buttonStyle(.plain)
                .haptic(.selection, trigger: favorite)
                .accessibilityIdentifier("chat-favorite-button")
            }
        }
        .padding(.bottom, Tokens.Space.s)
    }

    private func heading(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.caption.weight(.medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, Tokens.Space.xl)
            .padding(.vertical, Tokens.Space.s)
            .accessibilityAddTraits(.isHeader)
    }

    private func box(_ text: String, lines: Int, fill: AnyShapeStyle) -> some View {
        Text(text)
            .font(.subheadline.weight(.semibold))
            .lineLimit(lines)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Tokens.Space.l)
            .background(fill, in: .rect(cornerRadius: Tokens.Radius.sm))
            .padding(.horizontal, Tokens.Space.l)
            .padding(.bottom, Tokens.Space.xs)
    }

    @ViewBuilder
    private func row(_ title: String, symbol: String, id: String, action: (() -> Void)?) -> some View {
        let label = rowLabel(title) { Image(systemName: symbol).foregroundStyle(.secondary) }
        if let action {
            Button(action: action) { label }
                .buttonStyle(.plain)
                .accessibilityIdentifier(id)
        } else {
            label.accessibilityElement(children: .combine)
        }
    }

    private func rowLabel(_ title: String, @ViewBuilder icon: () -> some View) -> some View {
        HStack(spacing: Tokens.Space.l) {
            icon().frame(width: Tokens.Icon.lg).accessibilityHidden(true)
            Text(title).font(.body)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Tokens.Space.xl)
        .padding(.vertical, Tokens.Space.s)
        .frame(minHeight: Tokens.Size.tapTargetIOS)
        .contentShape(.rect)
    }
}

/// Dims the chat behind an open prompt panel; a tap closes it.
struct PromptPanelScrim: View {
    let close: () -> Void

    var body: some View {
        Color.black.opacity(0.2)
            .ignoresSafeArea()
            .contentShape(.rect)
            .onTapGesture(perform: close)
            .transition(.opacity)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel("Close the prompt")
    }
}

/// Full-width Liquid Glass ribbon directly under the navigation bar: gives the
/// chat title and model line room to breathe. The prompts filter shows only
/// as the selected toolbar button, so filtering adds nothing here.
///
/// A chat with prompts to show has a `PromptTitleRibbon` instead.
struct ChatTitleRibbon: View {
    let title: String
    let subtitle: String
    var role: RibbonRole? = nil
    let favorite: FavoriteTarget?
    let canOpenSession: Bool
    let openSession: () -> Void
    let toggleFavorite: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            if let role { RibbonRoleBadge(held: role) }
            session
            if let favorite {
                Button(action: toggleFavorite) {
                    FavoriteStarIcon(favorite: favorite.favorite)
                        .font(.body.weight(.semibold))
                        .frame(width: 32, height: 32)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .haptic(.selection, trigger: favorite.favorite)
                .accessibilityIdentifier("chat-favorite-button")
                .accessibilityLabel(favorite.favorite ? "Remove from Favorites" : "Add to Favorites")
                .accessibilityAddTraits(favorite.favorite ? .isSelected : [])
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .chatBarGlass(.rect(cornerRadius: 18))
        .frame(maxWidth: ChatDocument.readableWidth + 40)
        .padding(.horizontal, 14)
        .padding(.top, 4)
        .padding(.bottom, 2)
    }

    /// What VoiceOver reads for the session button: every line it shows,
    /// or the title when it shows none.
    static func sessionLabel(title: String, subtitle: String, fallback: String) -> String {
        let lines = [title, subtitle].filter { !$0.isEmpty }
        return lines.isEmpty ? fallback : lines.joined(separator: ", ")
    }

    private var session: some View {
        Button(action: openSession) {
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                RibbonSubtitle(held: role, subtitle: subtitle)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("chat-session-title")
        .accessibilityLabel(Self.sessionLabel(title: title, subtitle: RibbonSubtitle.words(role, subtitle), fallback: title))
        .disabled(!canOpenSession)
        .accessibilityHint(canOpenSession ? "Shows the session's settings" : "")
    }
}
