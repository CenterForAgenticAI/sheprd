import SheprdRemoteCore
import SwiftUI
import UIKit

/// Inline ACP agent sign-in card rendered inside `ChatScreen` whenever an agent
/// on a remote host (such as a freshly deployed DigitalOcean server) requires
/// authentication. Supports device-code login, in-app Safari OAuth, and API key
/// entry without leaving the app.
struct AgentAuthCard: View {
    let auth: AuthPrompt
    let send: (ChatCommand) -> Void

    @State private var codeInput = ""
    @State private var copiedCode = false
    @State private var browserURL: URL?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "person.badge.key.fill")
                    .foregroundStyle(Color.accentColor)
                Text("Sign in to \(auth.agentName)")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                if case .inProgress = auth.state {
                    Button("Cancel") { send(.cancelAuth) }
                        .font(.caption)
                }
            }

            switch auth.state {
            case let .required(message):
                Text(message)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                methodButtons

            case let .inProgress(_, urlString, userCode, instructions, expectsCode, codeLabel):
                Text(instructions)
                    .font(.caption)
                    .foregroundStyle(.secondary)

                if let userCode, !userCode.isEmpty {
                    Button {
                        UIPasteboard.general.string = userCode
                        copiedCode = true
                    } label: {
                        HStack {
                            Text(userCode)
                                .font(.title3.monospaced().weight(.bold))
                            Spacer()
                            Label(copiedCode ? "Copied" : "Copy code", systemImage: copiedCode ? "checkmark" : "doc.on.doc")
                                .font(.caption.weight(.medium))
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(Color.accentColor.opacity(0.14), in: RoundedRectangle(cornerRadius: 10))
                    }
                    .buttonStyle(.plain)
                }

                if let urlString, let url = URL(string: urlString) {
                    Button {
                        if let userCode, !userCode.isEmpty {
                            UIPasteboard.general.string = userCode
                            copiedCode = true
                        }
                        browserURL = url
                    } label: {
                        Label("Open Sign-In Page", systemImage: "safari.fill")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.regular)
                }

                if expectsCode {
                    HStack(spacing: 8) {
                        SecureField(codeLabel ?? "Code or API key", text: $codeInput)
                            .textFieldStyle(.roundedBorder)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        Button("Submit") {
                            let trimmed = codeInput.trimmingCharacters(in: .whitespacesAndNewlines)
                            guard !trimmed.isEmpty else { return }
                            codeInput = ""
                            send(.submitAuthCode(value: trimmed))
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(codeInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                } else if urlString == nil && userCode == nil {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text("Waiting for sign-in link…")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

            case let .failed(message):
                Label(message, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
                methodButtons
            }
        }
        .padding(14)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
        .overlay(
            RoundedRectangle(cornerRadius: 16)
                .stroke(Color.accentColor.opacity(0.35), lineWidth: 1)
        )
        .padding(.horizontal, 14)
        .sheet(isPresented: Binding(
            get: { browserURL != nil },
            set: { if !$0 { browserURL = nil } }
        )) {
            if let browserURL {
                SafariView(url: browserURL).ignoresSafeArea()
            }
        }
    }

    private var methodButtons: some View {
        VStack(spacing: 8) {
            ForEach(auth.methods) { method in
                Button {
                    codeInput = ""
                    copiedCode = false
                    send(.startAuth(methodID: method.id))
                } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(method.name).font(.subheadline.weight(.medium))
                            if let desc = method.description {
                                Text(desc).font(.caption2).foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        Image(systemName: iconName(method.kind))
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)
            }
        }
    }

    private func iconName(_ kind: AuthMethodKind) -> String {
        switch kind {
        case .oauth: "safari"
        case .deviceCode: "number.square"
        case .apiKey: "key.fill"
        case .other: "person.badge.key"
        }
    }
}
