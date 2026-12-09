import SwiftUI
import UIKit

extension View {
    /// Marks a vault screen: while one shows, the app's windows are covered
    /// whenever the scene is not active, so the app switcher's snapshot
    /// shows no names or values.
    func vaultShielded() -> some View { modifier(VaultShieldModifier()) }
}

private struct VaultShieldModifier: ViewModifier {
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        content
            .onAppear { VaultShield.shared.screens += 1 }
            .onDisappear { VaultShield.shared.screens -= 1 }
            .onChange(of: phase, initial: true) { _, phase in
                VaultShield.shared.inactive = phase != .active
                VaultShield.shared.background = phase == .background
            }
    }
}

/// One cover for every window of the app, shown while a vault screen is on
/// screen and the scene is inactive or in the background. The vault's own
/// biometric prompt makes the scene inactive, which alone does not cover,
/// so the prompt does not flash over a cover; a scene that goes to the
/// background is always covered, prompt or not, before the system takes
/// the app switcher's snapshot.
@MainActor
final class VaultShield {
    static let shared = VaultShield()

    var screens = 0 { didSet { update() } }
    var inactive = false { didSet { update() } }
    var background = false { didSet { update() } }
    var prompting = false { didSet { update() } }
    private var covers: [UIWindow] = []

    private func update() {
        let covered = screens > 0 && (background || (inactive && !prompting))
        guard covered else {
            covers.forEach { $0.isHidden = true }
            covers = []
            return
        }
        guard covers.isEmpty else { return }
        for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
            let window = UIWindow(windowScene: scene)
            window.windowLevel = .alert + 2
            window.rootViewController = UIHostingController(rootView: VaultCover())
            window.isHidden = false
            covers.append(window)
        }
    }
}

private struct VaultCover: View {
    var body: some View {
        ZStack {
            Rectangle().fill(.regularMaterial).ignoresSafeArea()
            Image(systemName: "lock.rectangle.stack.fill")
                .font(.largeTitle)
                .foregroundStyle(.secondary)
                .accessibilityLabel("Vault hidden")
        }
    }
}
