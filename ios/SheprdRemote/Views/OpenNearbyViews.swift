import SheprdRemoteCore
import SwiftUI

/// Opening the chat on screen in Sheprd on the computer it runs on, once
/// the phone is near that computer (`OpenNearby`): a capsule over the
/// composer offers it, the bar's button does it, or it happens on its own.
@MainActor
@Observable
final class OpenNearbyModel {
    private(set) var chat = NearbyChat()
    /// The computer's name, as the capsule says it.
    private(set) var computerName = ""
    private(set) var opening = false
    /// What became of the last tap, shown in the capsule for a moment.
    private(set) var outcome: Outcome?
    @ObservationIgnored private var clearing: Task<Void, Never>?

    enum Outcome: Equatable {
        case shown
        case failed(String)
    }

    /// The phone's nearness to the chat's computer changed, or the chat
    /// opened; opens it there when the setting says so.
    func update(near: Bool, computer: String, setting: OpenNearby, key: PaneKey, fleet: Fleet) {
        computerName = computer
        if chat.update(near: near, setting: setting) {
            open(key, fleet: fleet, automatic: true)
        }
        if !near { outcome = nil }
    }

    func dismiss() {
        chat.dismiss()
    }

    /// Asks the computer to show the chat in front. On the phone's own, a
    /// refusal is quiet: the computer was not in use, or Sheprd was closed.
    func open(_ key: PaneKey, fleet: Fleet, automatic: Bool) {
        guard !opening else { return }
        opening = true
        Task {
            defer { opening = false }
            do {
                try await fleet.showOnComputer(key, automatic: automatic)
                chat.didShow()
                say(.shown)
            } catch {
                // Tried once while near: a quiet refusal is not retried.
                if automatic { chat.didShow() } else { say(.failed(error.localizedDescription)) }
            }
        }
    }

    private func say(_ outcome: Outcome) {
        self.outcome = outcome
        clearing?.cancel()
        clearing = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled else { return }
            self?.outcome = nil
        }
    }
}

/// The capsule over the composer: "You're at Studio", with Open, while it
/// offers; what came of opening, for a moment after.
struct OpenNearbyCapsule: View {
    @Environment(AppModel.self) private var model
    @AppStorage(OpenNearby.key) private var setting = OpenNearby.fallback
    let key: PaneKey
    let nearby: OpenNearbyModel
    let width: CGFloat

    var body: some View {
        Group {
            if let outcome = nearby.outcome {
                result(outcome)
            } else if nearby.chat.showsCapsule(setting) {
                offer
            }
        }
        .animation(.snappy, value: nearby.outcome)
        .animation(.snappy, value: nearby.chat.showsCapsule(setting))
        .haptic(.success, trigger: nearby.outcome) { _, new in new == .shown }
    }

    private var name: String {
        LockState.shared.hidesNames ? "your computer" : nearby.computerName
    }

    private var offer: some View {
        HStack(spacing: 10) {
            Image(systemName: "macbook.and.iphone")
                .font(.title3).foregroundStyle(.tint)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text("You're at \(name)").font(.subheadline.weight(.semibold)).lineLimit(1)
                Text("Open this chat in Sheprd there").font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 8)
            Button {
                nearby.open(key, fleet: model.fleet, automatic: false)
            } label: {
                if nearby.opening { ProgressView().controlSize(.small) } else { Text("Open") }
            }
            .buttonStyle(.glassProminent)
            .font(.subheadline.weight(.semibold))
            .disabled(nearby.opening)
            Button {
                withAnimation(.snappy) { nearby.dismiss() }
            } label: {
                Image(systemName: "xmark").font(.caption.weight(.bold)).frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .accessibilityLabel("Not now")
        }
        .padding(.leading, 14).padding(.trailing, 8).padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
        .frame(maxWidth: width)
        .padding(.horizontal, 16)
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }

    private func result(_ outcome: OpenNearbyModel.Outcome) -> some View {
        HStack(spacing: 10) {
            switch outcome {
            case .shown:
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                Text("Showing on \(name)").font(.subheadline.weight(.semibold)).lineLimit(1)
            case let .failed(reason):
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                Text(reason).font(.subheadline).lineLimit(2)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .glassEffect(.regular, in: .capsule)
        .frame(maxWidth: width)
        .padding(.horizontal, 16)
        .transition(.move(edge: .bottom).combined(with: .opacity))
        .accessibilityElement(children: .combine)
    }
}

/// The bar's button, while the phone is near the chat's computer.
struct OpenNearbyButton: View {
    @Environment(AppModel.self) private var model
    let key: PaneKey
    let nearby: OpenNearbyModel

    var body: some View {
        Button {
            nearby.open(key, fleet: model.fleet, automatic: false)
        } label: {
            Image(systemName: "macbook.and.iphone")
        }
        .disabled(nearby.opening)
        .accessibilityLabel(LockState.shared.hidesNames ? "Open on your computer" : "Open on \(nearby.computerName)")
    }
}
