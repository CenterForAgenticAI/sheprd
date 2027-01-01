import SheprdRemoteCore
import SwiftUI
import UIKit

/// The steps to sign on this device: make its key, have GitHub know it, and
/// only then take the shared key from the computers, so that commits are
/// signed all along. Closed before the last step, nothing changed.
struct SigningSetupSheet: View {
    let computers: [Computer]
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var copied = false
    @State private var problem: String?
    @State private var fit = SheetFit()

    private enum Mark { case done, next, later }

    private var store: SharedSigningStore { model.sharedSigning }
    private var thisDevice: String { UIDevice.current.model }
    private var made: Bool { model.signing.key != nil }
    /// The computers ask a phone already, and none names a shared key.
    private var switched: Bool { store.approval == .phone && store.keys.isEmpty }
    private static let gitHub = URL(string: "https://github.com/settings/ssh/new")

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Sign on This \(thisDevice)").font(.title2.weight(.bold))
                    if !switched {
                        Text("Nothing changes until the last step.").foregroundStyle(.secondary)
                    }
                }
                step(1, made ? .done : .next, "Make a key on this \(thisDevice)", "It never leaves the secure chip.")
                step(2, !made ? .later : copied ? .done : .next, "Add it to GitHub", "As a Signing Key, beside the current one.")
                if !switched {
                    step(3, made && copied ? .next : .later, "Remove the shared key", removal)
                }
                if let problem {
                    Text(verbatim: problem).font(.footnote.weight(.medium)).foregroundStyle(Tokens.ToneInk.attention)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 24).padding(.top, 28).padding(.bottom, 12)
            .measuring($fit.content, frozen: false)
        }
        .scrollBounceBehavior(.basedOnSize)
        .safeAreaInset(edge: .bottom) { buttons.measuring($fit.bar) }
        .presentationDetents([fit.detent, .large])
        .presentationDragIndicator(.visible)
    }

    private func step(_ number: Int, _ mark: Mark, _ title: LocalizedStringKey, _ detail: LocalizedStringKey) -> some View {
        step(number, mark, title, Text(detail))
    }

    private func step(_ number: Int, _ mark: Mark, _ title: LocalizedStringKey, _ detail: Text) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: mark == .done ? "checkmark.circle.fill" : "\(number).circle.fill")
                .font(.title2)
                .foregroundStyle(mark == .done ? AnyShapeStyle(Tokens.Tone.ready) : mark == .next ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
                .accessibilityLabel(mark == .done ? Text("Done") : Text("Step \(number)"))
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                detail.font(.footnote).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }

    /// Which computers lose the key now, and which only later.
    private var removal: Text {
        let away = names(store.silent)
        let old = names(computers.map(\.device).filter { store.computers[$0] == .unsupported })
        let now = names(store.keys.values.flatMap(\.self))
        let parts = [
            now.isEmpty ? nil : String(localized: "From \(now) now."),
            away.isEmpty ? nil : String(localized: "From \(away) once back in reach. Until then, commits there can be signed without you."),
            old.isEmpty ? nil : String(localized: "\(old) needs a newer Sheprd first."),
        ].compactMap(\.self)
        return parts.isEmpty ? Text("Your computers have none.") : Text(verbatim: parts.joined(separator: " "))
    }

    private func names(_ devices: [String]) -> String {
        computers.filter { devices.contains($0.device) }.map(\.name).formatted(.list(type: .and))
    }

    private var buttons: some View {
        VStack(spacing: 10) {
            if !made {
                primary("Make Key", "signing-make", make)
            } else if copied {
                primary(switched ? "I Added It" : "I Added It: Switch", "signing-switch", finish)
                secondary("Open GitHub Again", openGitHub)
            } else {
                primary("Copy and Open GitHub", "signing-github", openGitHub)
                secondary(switched ? "I Added It" : "I Added It: Switch", finish)
            }
        }
        .padding(.horizontal, 24).padding(.top, 10).padding(.bottom, 8)
    }

    private func primary(_ title: LocalizedStringKey, _ id: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Text(title).frame(maxWidth: .infinity) }
            .buttonStyle(.glassProminent).controlSize(.large).accessibilityIdentifier(id)
    }

    private func secondary(_ title: LocalizedStringKey, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Text(title).frame(maxWidth: .infinity) }.buttonStyle(.glass).controlSize(.large)
    }

    private func make() {
        problem = nil
        do {
            try model.signing.makeKey()
            Feedback.shared.touch(.select)
        } catch {
            problem = error.localizedDescription
        }
    }

    private func openGitHub() {
        guard let key = model.signing.key, let url = Self.gitHub else { return }
        UIPasteboard.general.string = SSHSignature.publicKey(key) + " Sheprd (\(thisDevice))"
        copied = true
        openURL(url)
    }

    private func finish() {
        Feedback.shared.touch(.send)
        // Shown at once; each computer hears it as it can be reached. Also
        // where another device had it chosen, for this one to remember.
        let (store, devices) = (store, computers.map(\.device))
        Task { await store.choose(.phone, devices: devices) }
        dismiss()
    }
}
