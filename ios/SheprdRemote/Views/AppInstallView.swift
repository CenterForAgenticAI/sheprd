import SheprdRemoteCore
import SwiftUI
import UIKit

/// A shared iOS app (`.ipa`): asks the computer for its install link, then
/// hands the `itms-services` link to iOS, which fetches the app through the
/// relay and installs it over this one.
struct AppInstallView: View {
    let file: SharedFileLink
    let device: String
    @Environment(AppModel.self) private var model
    @State private var link: InstallLink?
    @State private var problem: String?
    @State private var attempt = 0
    private enum Action {
        case install
        case safari
    }

    @State private var opened = false
    /// Asking the computer again for the link before opening it.
    @State private var opening: Action?

    var body: some View {
        Group {
            if let link {
                ContentUnavailableView {
                    Label(link.title, systemImage: "app.badge.checkmark")
                } description: {
                    Text(opened
                        ? "Version \(link.version). Confirm Install in the alert; the app downloads on the Home Screen."
                        : "Version \(link.version). Replaces an OTA copy in place. From TestFlight, open the install page in Safari, delete Sheprd (pairings stay in Keychain), then install.")
                } actions: {
                    VStack(spacing: Tokens.Space.l) {
                        Button {
                            Task { await openLink(.install) }
                        } label: {
                            Group {
                                if opening == .install {
                                    ProgressView()
                                } else {
                                    Label(opened ? "Install Again" : "Install", systemImage: "arrow.down.app")
                                }
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .buttonKind(.prominent)
                        .disabled(opening != nil)
                        if let page = URL(string: link.page) {
                            Button {
                                Task { await openLink(.safari) }
                            } label: {
                                Group {
                                    if opening == .safari {
                                        ProgressView()
                                    } else {
                                        Label("Open in Safari", systemImage: "safari")
                                    }
                                }
                                .frame(maxWidth: .infinity)
                            }
                            .buttonKind(.secondary)
                            .disabled(opening != nil)
                            ShareLink(item: page) {
                                Label("Share Install Page", systemImage: "square.and.arrow.up")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonKind(.secondary)
                            .disabled(opening != nil)
                        }
                    }
                    .controlSize(.large)
                    .frame(maxWidth: 300)
                }
            } else if let problem {
                ContentUnavailableView {
                    Label("Can’t Install", systemImage: "app.badge")
                } description: {
                    Text(problem)
                } actions: {
                    Button {
                        attempt += 1
                    } label: {
                        Text("Try Again").frame(maxWidth: .infinity)
                    }
                    .buttonKind(.prominent)
                    .controlSize(.large)
                    .frame(maxWidth: 300)
                }
            } else {
                ProgressView("Opening install link…")
            }
        }
        .task(id: attempt) {
            problem = nil
            do {
                let opened = try await model.fleet.call(device) { [file] client, token in
                    try await client.installLink(file, bearer: token)
                }
                try Task.checkCancellation()
                link = opened
            } catch {
                if !Task.isCancelled { problem = error.localizedDescription }
            }
        }
    }

    /// Asks the computer for the link again, which keeps it open another
    /// hour however long this screen stayed up, then opens either the
    /// `itms-services` install link or the relay install page in Safari.
    private func openLink(_ action: Action) async {
        opening = action
        defer { opening = nil }
        do {
            let fresh = try await model.fleet.call(device) { [file] client, token in
                try await client.installLink(file, bearer: token)
            }
            link = fresh
            let target = action == .install ? fresh.install : fresh.page
            guard let url = URL(string: target) else { return }
            if action == .install { opened = true }
            await UIApplication.shared.open(url)
        } catch {
            problem = error.localizedDescription
            link = nil
        }
    }
}
