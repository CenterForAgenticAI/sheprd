import SheprdRemoteCore
import SwiftUI

extension EnvironmentValues {
    /// The typeface selected in Settings, applied across screens and code blocks.
    @Entry var appFont: AppFont = .system
    /// The text size selected in Settings.
    @Entry var appTextSize: AppTextSize = .standard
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
    @AppStorage(AppAppearance.key) private var appearance = AppAppearance.system
    @AppStorage(AppFont.key) private var appFont = AppFont.system
    @AppStorage(AppTextSize.key) private var textSize = AppTextSize.standard

    func body(content: Content) -> some View {
        let base = content
            .preferredColorScheme(scheme)
            .environment(\.appFont, appFont)
            .environment(\.appTextSize, textSize)
            .fontDesign(appFont.systemDesign)
            .font(appFont.regularPostScriptName != nil ? appFont.font(for: .body) : nil)

        if let dynamicSize {
            base.dynamicTypeSize(dynamicSize)
        } else {
            base
        }
    }

    private var scheme: ColorScheme? {
        switch appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    private var dynamicSize: DynamicTypeSize? {
        switch textSize {
        case .compact: .medium
        case .standard: nil
        case .large: .xLarge
        case .extraLarge: .xxLarge
        }
    }
}
