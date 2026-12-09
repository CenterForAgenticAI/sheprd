import SheprdRemoteCore
import SwiftUI
import UIKit

extension EnvironmentValues {
    /// The typeface selected in Settings, applied across screens and code blocks.
    @Entry var appFont: AppFont = .system
    /// The text size selected in Settings.
    @Entry var appTextSize: AppTextSize = .standard
}

extension AppTextSize {
    /// Dynamic Type size for this setting, or `nil` for `standard` so the
    /// window follows the system Dynamic Type setting.
    var dynamicTypeSize: DynamicTypeSize? {
        switch self {
        case .compact: .small
        case .standard: nil
        case .large: .xLarge
        case .extraLarge: .xxLarge
        }
    }

    /// UIKit content size category override for UIKit-backed lists and chats,
    /// or `nil` for `standard` so UIKit inherits the system setting.
    var contentSizeCategory: UIContentSizeCategory? {
        dynamicTypeSize.map(UIContentSizeCategory.init)
    }
}

extension AppFont {
    /// SwiftUI system design for built-in families.
    var systemDesign: Font.Design {
        switch self {
        case .system: .default
        case .rounded: .rounded
        case .serif: .serif
        case .mono, .firaCode, .monaspaceNeon, .monaspaceKrypton, .victorMono, .fantasque: .monospaced
        }
    }

    /// Resolves a SwiftUI `Font` for a semantic text style, using the bundled geek typeface when selected.
    func font(for style: Font.TextStyle, weight: Font.Weight = .regular, scale: Double = 1.0) -> Font {
        let baseSize: CGFloat = switch style {
        case .largeTitle: 34
        case .title: 28
        case .title2: 22
        case .title3: 20
        case .headline: 17
        case .body: 17
        case .callout: 16
        case .subheadline: 15
        case .footnote: 13
        case .caption: 12
        case .caption2: 11
        @unknown default: 17
        }
        let isBold = weight == .bold || weight == .semibold || weight == .heavy || weight == .black
        if let name = isBold ? boldPostScriptName : regularPostScriptName {
            let adjusted = baseSize * (isMonospace ? 0.92 : 1.0) * scale
            return .custom(name, size: adjusted, relativeTo: style)
        }
        return .system(style, design: systemDesign, weight: weight)
    }

    /// Monospace font for code blocks and technical snippets: follows the user's chosen geek font when monospace.
    func codeFont(size: CGFloat = 13, relativeTo style: Font.TextStyle = .footnote) -> Font {
        if let name = regularPostScriptName {
            return .custom(name, size: size, relativeTo: style)
        }
        return .system(size: size, design: .monospaced)
    }
}

/// Applies the appearance, typeface, and text size chosen in Settings to a window.
struct Appearance: ViewModifier {
    /// Draws in this scheme instead of the saved one, without changing it.
    private let forced: ColorScheme?
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system
    @AppStorage(AppFont.key) private var appFont = AppFont.system
    @AppStorage(AppTextSize.key) private var textSize = AppTextSize.standard
    @Environment(\.dynamicTypeSize) private var inheritedDynamicTypeSize

    init(forced: ColorScheme? = nil) {
        self.forced = forced
    }

    func body(content: Content) -> some View {
        // Keep a single unconditional modifier chain: branching on whether a
        // text size override is active changes structural identity at the root
        // of the window and resets navigation back to the Home tab.
        content
            .preferredColorScheme(scheme)
            .environment(\.appFont, appFont)
            .environment(\.appTextSize, textSize)
            .fontDesign(appFont.systemDesign)
            .font(appFont.regularPostScriptName != nil ? appFont.font(for: .body) : nil)
            .dynamicTypeSize(textSize.dynamicTypeSize ?? inheritedDynamicTypeSize)
            .background(WindowTextSizeBridge(category: textSize.contentSizeCategory).frame(width: 0, height: 0))
    }

    private var scheme: ColorScheme? {
        if let forced { return forced }
        return switch appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

/// Mirrors the chosen `AppTextSize` into the hosting `UIWindow`'s trait
/// overrides so UIKit-backed screens (Home, Chat, Workspaces, GitHub, and
/// Composer) rescale immediately alongside SwiftUI views.
private struct WindowTextSizeBridge: UIViewRepresentable {
    let category: UIContentSizeCategory?

    func makeUIView(context: Context) -> BridgeView {
        BridgeView(category: category)
    }

    func updateUIView(_ view: BridgeView, context: Context) {
        view.update(category: category)
    }

    final class BridgeView: UIView {
        private var category: UIContentSizeCategory?

        init(category: UIContentSizeCategory?) {
            self.category = category
            super.init(frame: .zero)
            isUserInteractionEnabled = false
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            apply()
        }

        func update(category: UIContentSizeCategory?) {
            self.category = category
            apply()
        }

        private func apply() {
            guard let window else { return }
            Self.apply(category, to: window)
        }

        static func apply(_ category: UIContentSizeCategory?, to window: UIWindow) {
            if let category {
                let alreadySet = window.traitOverrides.contains(UITraitPreferredContentSizeCategory.self)
                    && window.traitOverrides.preferredContentSizeCategory == category
                if !alreadySet {
                    window.traitOverrides.preferredContentSizeCategory = category
                }
            } else if window.traitOverrides.contains(UITraitPreferredContentSizeCategory.self) {
                window.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
            }
        }
    }
}
