/// Typeface preference shared across iOS and Android, including bundled developer monospace fonts.
public enum AppFont: String, CaseIterable, Identifiable, Sendable {
    case system
    case rounded
    case serif
    case mono
    case firaCode = "fira_code"
    case monaspaceNeon = "monaspace_neon"
    case monaspaceKrypton = "monaspace_krypton"
    case victorMono = "victor_mono"
    case fantasque

    /// Where the choice is kept in `UserDefaults`.
    public static let key = "appFont"

    public var id: Self { self }

    public var title: String {
        switch self {
        case .system: "System"
        case .rounded: "Rounded"
        case .serif: "Serif"
        case .mono: "System Mono"
        case .firaCode: "Fira Code"
        case .monaspaceNeon: "Monaspace Neon"
        case .monaspaceKrypton: "Monaspace Krypton"
        case .victorMono: "Victor Mono"
        case .fantasque: "Fantasque Mono"
        }
    }

    public var subtitle: String {
        switch self {
        case .system: "Default sans-serif"
        case .rounded: "Soft geometric"
        case .serif: "Editorial serif"
        case .mono: "Native monospace"
        case .firaCode: "Ligature dev mono"
        case .monaspaceNeon: "GitHub neo-grotesque"
        case .monaspaceKrypton: "Mechanical hacker mono"
        case .victorMono: "Crisp narrow mono"
        case .fantasque: "Playful geek mono"
        }
    }

    public var isMonospace: Bool {
        switch self {
        case .system, .rounded, .serif: false
        case .mono, .firaCode, .monaspaceNeon, .monaspaceKrypton, .victorMono, .fantasque: true
        }
    }

    /// Bundled PostScript regular font name, or `nil` for built-in system designs.
    public var regularPostScriptName: String? {
        switch self {
        case .system, .rounded, .serif, .mono: nil
        case .firaCode: "FiraCode-Regular"
        case .monaspaceNeon: "MonaspaceNeon-Regular"
        case .monaspaceKrypton: "MonaspaceKrypton-Regular"
        case .victorMono: "VictorMono-Regular"
        case .fantasque: "FantasqueSansMono-Regular"
        }
    }

    /// Bundled PostScript bold font name, or `nil` for built-in system designs.
    public var boldPostScriptName: String? {
        switch self {
        case .system, .rounded, .serif, .mono: nil
        case .firaCode: "FiraCode-Bold"
        case .monaspaceNeon: "MonaspaceNeon-Bold"
        case .monaspaceKrypton: "MonaspaceKrypton-Bold"
        case .victorMono: "VictorMono-Bold"
        case .fantasque: "FantasqueSansMono-Bold"
        }
    }
}

/// Text size preference shared across iOS and Android.
public enum AppTextSize: String, CaseIterable, Identifiable, Sendable {
    case compact
    case standard
    case large
    case extraLarge = "extra_large"

    /// Where the choice is kept in `UserDefaults`.
    public static let key = "appTextSize"

    public var id: Self { self }

    public var title: String {
        switch self {
        case .compact: "Compact"
        case .standard: "Standard"
        case .large: "Large"
        case .extraLarge: "Extra Large"
        }
    }

    /// Relative scale factor applied to custom fonts.
    public var scale: Double {
        switch self {
        case .compact: 0.90
        case .standard: 1.00
        case .large: 1.12
        case .extraLarge: 1.25
        }
    }
}
