import SheprdRemoteCore
import SwiftUI
import UIKit
import XCTest
@testable import SheprdRemote

/// Changing Settings > Font & Text Size's text size must keep `RootView`'s
/// identity intact (never kicking the user back to the Home tab) and update
/// both SwiftUI's Dynamic Type and the hosting `UIWindow`'s trait overrides
/// so UIKit-backed screens rescale immediately.
@MainActor
final class AppearanceTextSizeTests: XCTestCase {
    func testChangingTextSizePreservesStateAndUpdatesWindowTraits() async throws {
        let defaults = UserDefaults.standard
        let previous = defaults.object(forKey: AppTextSize.key)
        defaults.set(AppTextSize.standard.rawValue, forKey: AppTextSize.key)
        defer {
            if let previous {
                defaults.set(previous, forKey: AppTextSize.key)
            } else {
                defaults.removeObject(forKey: AppTextSize.key)
            }
        }

        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let probe = StateProbe()
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        let host = UIHostingController(rootView: ProbeRoot(probe: probe).modifier(Appearance()))
        window.rootViewController = host
        window.isHidden = false
        defer { window.isHidden = true }

        let systemCategory = host.traitCollection.preferredContentSizeCategory
        let systemDynamic = DynamicTypeSize(systemCategory) ?? .large
        let systemTitleSize = HomeRowStyle(
            traits: UITraitCollection(preferredContentSizeCategory: systemCategory),
            titleLines: 1,
            detailLines: 2
        ).title.pointSize

        try await settle { probe.token != nil && probe.dynamicType == systemDynamic }
        let initialToken = try XCTUnwrap(probe.token)
        XCTAssertFalse(window.traitOverrides.contains(UITraitPreferredContentSizeCategory.self))

        var pointSizes: [AppTextSize: CGFloat] = [:]
        pointSizes[.standard] = HomeRowStyle(traits: window.traitCollection, titleLines: 1, detailLines: 2).title.pointSize
        XCTAssertEqual(pointSizes[.standard], systemTitleSize)

        for size in [AppTextSize.compact, .large, .extraLarge] {
            defaults.set(size.rawValue, forKey: AppTextSize.key)
            let expectedDynamic = try XCTUnwrap(size.dynamicTypeSize)
            let expectedCategory = try XCTUnwrap(size.contentSizeCategory)
            try await settle {
                probe.dynamicType == expectedDynamic
                    && window.traitCollection.preferredContentSizeCategory == expectedCategory
            }
            XCTAssertEqual(probe.token, initialToken, "Switching to \(size.rawValue) recreated the root view")
            XCTAssertEqual(window.traitOverrides.preferredContentSizeCategory, expectedCategory)
            pointSizes[size] = HomeRowStyle(traits: window.traitCollection, titleLines: 1, detailLines: 2).title.pointSize
        }

        // Switching back to Standard removes the window override without
        // recreating the root view and restores the system text size.
        defaults.set(AppTextSize.standard.rawValue, forKey: AppTextSize.key)
        try await settle {
            !window.traitOverrides.contains(UITraitPreferredContentSizeCategory.self)
                && probe.dynamicType == systemDynamic
                && window.traitCollection.preferredContentSizeCategory == systemCategory
        }
        XCTAssertEqual(probe.token, initialToken, "Switching back to standard recreated the root view")
        XCTAssertEqual(
            HomeRowStyle(traits: window.traitCollection, titleLines: 1, detailLines: 2).title.pointSize,
            systemTitleSize
        )

        // Compare ordering among the fixed override sizes so the test stays
        // independent of whatever system Dynamic Type the device uses.
        let compact = try XCTUnwrap(pointSizes[.compact])
        let large = try XCTUnwrap(pointSizes[.large])
        let extraLarge = try XCTUnwrap(pointSizes[.extraLarge])
        XCTAssertLessThan(compact, large)
        XCTAssertLessThan(large, extraLarge)
    }

    private func settle(timeout: Duration = .seconds(3), until condition: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now + timeout
        while !condition() {
            if ContinuousClock.now >= deadline {
                XCTFail("Condition did not settle within \(timeout)")
                return
            }
            try await Task.sleep(for: .milliseconds(20))
        }
    }
}

@MainActor
private final class StateProbe {
    var token: UUID?
    var dynamicType: DynamicTypeSize?
}

private struct ProbeRoot: View {
    let probe: StateProbe
    @State private var token = UUID()
    @Environment(\.dynamicTypeSize) private var dynamicType

    var body: some View {
        Color.clear
            .onAppear {
                probe.token = token
                probe.dynamicType = dynamicType
            }
            .onChange(of: dynamicType) { _, next in
                probe.token = token
                probe.dynamicType = next
            }
    }
}
