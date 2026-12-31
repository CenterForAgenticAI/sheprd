import SheprdRemoteCore
import SwiftUI

extension View {
    /// The commit waiting for this device's signature, over this view
    /// `when` nothing else covers it.
    func signingSheet(_ model: AppModel, when: Bool) -> some View {
        sheet(item: Binding(
            get: { when ? model.signing.shown : nil },
            set: { if $0 == nil, let shown = model.signing.shown { model.signing.putOff(shown.id) } }
        )) { one in
            SigningSheet(one: one).environment(model)
        }
    }
}

/// One commit or tag to sign: a short sheet, as a permission request is.
/// What this device checked reads as fact; what only the computer says is
/// worded as what it says.
struct SigningSheet: View {
    let one: PendingSignature
    @Environment(AppModel.self) private var model
    @State private var expanded = false
    @State private var fit = SheetFit()

    private var store: SigningStore { model.signing }
    private var object: SigningObject { one.object }
    private var busy: Bool { store.step == .unlocking || store.step == .sending }
    /// An email is only wrong once the right one is known.
    private var stranger: Bool { !store.emails.isEmpty && !store.isKnown(object.committer) }
    /// Written by someone else than who commits it: a cherry-pick, or not.
    private var authored: Bool { object.author != object.committer }
    private var strangeAuthor: Bool { authored && !store.emails.isEmpty && !store.isKnown(object.author) }
    /// A tag covers files this device has not seen, so it is never sure.
    private var doubtful: Bool { stranger || strangeAuthor || one.changes == nil }
    private var parents: [String] { if case let .commit(_, parents) = object.kind { parents } else { [] } }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: object.subject).font(.title3.weight(.semibold))
                    if expanded, !object.body.isEmpty {
                        Text(verbatim: object.body).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                if stranger {
                    warning("person.fill.questionmark", "The committer is not you",
                            "\(object.committer.name), \(object.committer.email)")
                } else if store.emails.isEmpty {
                    Text("Committed by \(object.committer.name), \(object.committer.email)")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                if strangeAuthor {
                    warning("person.fill.questionmark", "The author is not you",
                            "\(object.author.name), \(object.author.email)")
                } else if authored {
                    Text("Written by \(object.author.name), \(object.author.email)")
                        .font(.footnote).foregroundStyle(.secondary)
                }
                if let changes = one.changes {
                    files(changes)
                    if parents.count > 1 {
                        Text("Merges \(parents.dropFirst().map(short).formatted(.list(type: .and))) into \(short(parents[0])). The files are those that change in \(short(parents[0])).")
                            .font(.footnote).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                } else if case let .tag(_, target, _) = object.kind, let tagged = one.tagged {
                    warning("tag", "Check the commit it tags",
                            String(localized: "\(short(target)), “\(tagged.subject)”, committed by \(tagged.committer.name), \(tagged.committer.email). Its files were not checked."))
                } else if case let .tag(_, target, type) = object.kind {
                    warning("tag", "Contents not checked",
                            String(localized: "It tags \(SigningObject.visible(type)) \(short(target)). This \(UIDevice.current.model) cannot show what is in it."))
                } else {
                    warning("doc.questionmark", "Files not checked",
                            String(localized: "\(one.request.computer) did not send all the changes, so this \(UIDevice.current.model) cannot list them."))
                }
                if case let .failed(message) = store.step {
                    Text(verbatim: message).font(.footnote.weight(.medium)).foregroundStyle(Tokens.ToneInk.attention)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 24).padding(.top, 28).padding(.bottom, 12)
            .measuring($fit.content, frozen: expanded)
        }
        .scrollBounceBehavior(.basedOnSize)
        .safeAreaInset(edge: .bottom) { answers.measuring($fit.bar) }
        .presentationDetents([fit.detent, .large], selection: Binding(
            get: { expanded ? .large : fit.detent }, set: { expanded = $0 == .large }
        ))
        .presentationContentInteraction(.resizes)
        .presentationDragIndicator(.visible)
        .interactiveDismissDisabled(busy)
        .accessibilityIdentifier("signing-sheet")
        #if DEBUG
        .task { if UserDefaults.standard.string(forKey: "signingDemo") == "files" { expanded = true } }
        #endif
    }

    private var header: some View {
        HStack(spacing: 12) {
            Image(systemName: "signature").font(.title3).foregroundStyle(.tint)
                .frame(width: 40, height: 40)
                .background(.tint.opacity(0.15), in: .rect(cornerRadius: 12))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                if case let .tag(name, _, _) = object.kind {
                    Text("Sign the tag \(SigningObject.visible(name))?").font(.headline)
                } else if parents.count > 1 {
                    Text("Sign this merge?").font(.headline)
                } else {
                    Text("Sign this commit?").font(.headline)
                }
                Text(claim).font(.footnote).foregroundStyle(.secondary).lineLimit(expanded ? nil : 1)
            }
            Spacer(minLength: 0)
        }
    }

    /// The repository and branch are in no signed byte: the computer's word.
    private var claim: String {
        let said = [one.request.repository, one.request.branch].compactMap(\.self).map { SigningObject.visible($0) }
        let place = said.isEmpty ? SigningObject.visible(one.request.folder) : said.joined(separator: ", ")
        return String(localized: "\(one.request.computer) says: \(place)")
    }

    private func files(_ changes: [SignedChange]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { withAnimation(.snappy) { expanded.toggle() } } label: {
                HStack(spacing: 12) {
                    Image(systemName: "checkmark.seal.fill").font(.title3).foregroundStyle(Tokens.Tone.ready)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(changes.count == 1 ? "1 file changed" : "\(changes.count) files changed").font(.body.weight(.medium))
                        if !expanded, !changes.isEmpty {
                            Text(verbatim: summary(changes)).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                        .rotationEffect(.degrees(expanded ? 90 : 0))
                }
                .padding(14)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(expanded ? "Hides the files" : "Lists the files")
            if expanded {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(changes) { ChangeRow(change: $0) }
                }
                .padding(.horizontal, 14).padding(.bottom, 14)
            }
        }
        .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 16))
    }

    /// Enough of an id to compare with what Git prints.
    private func short(_ id: String) -> String { String(id.prefix(12)) }

    private func summary(_ changes: [SignedChange]) -> String {
        let names = changes.prefix(3).map(\.name).joined(separator: ", ")
        return changes.count > 3 ? "\(names), +\(changes.count - 3)" : names
    }

    private func warning(_ symbol: String, _ title: LocalizedStringKey, _ detail: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol).font(.title3).foregroundStyle(Tokens.Tone.held).frame(width: 26)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.subheadline.weight(.semibold))
                Text(verbatim: detail).font(.footnote).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(14)
        .background(Tokens.Tone.held.opacity(0.14), in: .rect(cornerRadius: 16))
        .accessibilityElement(children: .combine)
    }

    private var answers: some View {
        VStack(spacing: 10) {
            HStack(spacing: 12) {
                Button { store.deny(one, fleet: model.fleet) } label: { Text("Deny").frame(maxWidth: .infinity) }
                    .buttonStyle(.glass).controlSize(.large)
                Button { store.sign(one, fleet: model.fleet) } label: {
                    Group {
                        if busy {
                            ProgressView()
                        } else {
                            Label(doubtful ? "Sign anyway" : "Sign", systemImage: VaultKeys.biometryName == "Touch ID" ? "touchid" : "faceid")
                        }
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent).controlSize(.large)
            }
            .disabled(busy)
            TimelineView(.periodic(from: .now, by: 1)) { now in timeLeft(at: now.date) }
        }
        .padding(.horizontal, 24).padding(.top, 10).padding(.bottom, 8)
    }

    /// What silence comes to: a commit goes on without a signature, unless
    /// the person wants none; a tag fails.
    private func timeLeft(at now: Date) -> some View {
        let left = max(0, Int(one.deadline.timeIntervalSince(now)))
        let clock = Duration.seconds(left).formatted(.time(pattern: .minuteSecond))
        return Label(one.failsUnsigned ? "Fails in \(clock)" : "Goes unsigned in \(clock)", systemImage: "timer")
            .font(.footnote.weight(.medium).monospacedDigit())
            .foregroundStyle(.secondary)
    }
}

private struct ChangeRow: View {
    let change: SignedChange

    private var tint: Color {
        switch change.mark {
        case .added: Tokens.Tone.ready
        case .modified: Tokens.Tone.held
        case .deleted: Tokens.Tone.attention
        }
    }

    private var word: String {
        switch change.mark {
        case .added: String(localized: "Added")
        case .modified: String(localized: "Changed")
        case .deleted: String(localized: "Deleted")
        }
    }

    var body: some View {
        HStack(spacing: 12) {
            Text(verbatim: change.mark.rawValue)
                .font(.caption.weight(.bold).monospaced())
                .frame(width: 24, height: 24)
                .background(tint.opacity(0.22), in: .rect(cornerRadius: 7))
                .accessibilityLabel(word)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: change.name)
                if !change.folder.isEmpty {
                    Text(verbatim: change.folder).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }
}
