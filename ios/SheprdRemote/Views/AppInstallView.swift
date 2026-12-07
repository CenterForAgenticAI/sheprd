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
    @State private var opened = false
    /// Asking the computer again for the link before opening it.
    @State private var opening = false

    var body: some View {
        Group {
            if let link {
                ContentUnavailableView {
                    Label(link.title, systemImage: "app.badge.checkmark")
                } description: {
                    Text(opened
                        ? "Version \(link.version). Confirm Install in the alert; the app downloads on the Home Screen."
                        : "Version \(link.version). It replaces the copy installed now.")
                } actions: {
                    Button {
                        Task { await install() }
                    } label: {
                        if opening {
                            ProgressView()
                        } else {
                            Text(opened ? "Install Again" : "Install")
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(opening)
                    if let page = URL(string: link.page) {
                        ShareLink("Share Install Page", item: page)
                    }
                }
            } else if let problem {
                ContentUnavailableView {
                    Label("Can’t Install", systemImage: "app.badge")
                } description: {
                    Text(problem)
                } actions: {
                    Button("Try Again") { attempt += 1 }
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
    /// hour however long this screen stayed up, then opens it with the
    /// system, not an in-app browser: only iOS itself handles
    /// `itms-services`.
    private func install() async {
        opening = true
        defer { opening = false }
        do {
            let fresh = try await model.fleet.call(device) { [file] client, token in
                try await client.installLink(file, bearer: token)
            }
            link = fresh
            guard let url = URL(string: fresh.install) else { return }
            opened = true
            await UIApplication.shared.open(url)
        } catch {
            problem = error.localizedDescription
            link = nil
        }
    }
}
