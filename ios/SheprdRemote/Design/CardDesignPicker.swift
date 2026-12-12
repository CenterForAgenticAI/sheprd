import SheprdRemoteCore
import SwiftUI
import UIKit

/// Where a card preview stands: being read, ready, or failed with why.
enum CardPreviewPhase {
    case loading
    case ready(UIImage)
    case failed(String)

    var image: UIImage? {
        if case let .ready(image) = self { image } else { nil }
    }
}

/// Picks the look of a share card: every design as a preview to swipe
/// through, with the neighbors peeking in from the sides, a segmented row to
/// jump to one, its name and what it shows, and one prominent button that
/// shares the picked card. A preview still being read keeps its design's
/// shape, so nothing moves when the card arrives. `load` is asked for each
/// design as its page comes near, so cards are read lazily.
struct CardDesignPicker: View {
    @Binding var selection: YouCardDesign
    let phase: (YouCardDesign) -> CardPreviewPhase
    let load: (YouCardDesign) -> Void
    /// While true, the button shows progress and takes no second tap.
    var preparing = false
    /// A line over the button: what is still read, or what went wrong.
    var note: String?
    var shareTitle = "Share"
    let share: () -> Void

    /// The page scrolled to, kept in step with `selection`.
    @State private var scrolled: YouCardDesign?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: Tokens.Space.xl) {
            carousel
            Picker("Design", selection: $selection) {
                ForEach(YouCardDesign.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, Tokens.Space.xl)
            VStack(spacing: Tokens.Space.xs) {
                Text(selection.title).font(.headline)
                Text(selection.blurb).font(.subheadline).foregroundStyle(.secondary)
            }
            .multilineTextAlignment(.center)
            .accessibilityElement(children: .combine)
            Spacer(minLength: 0)
            VStack(spacing: Tokens.Space.m) {
                if let note {
                    Text(note)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                Button(action: share) {
                    HStack(spacing: Tokens.Space.s) {
                        if preparing {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "square.and.arrow.up")
                        }
                        Text(preparing ? "Preparing card…" : shareTitle)
                    }
                    .font(.body.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS)
                }
                .buttonKind(.prominent)
                .disabled(preparing)
                .accessibilityHint("Shares the \(selection.title) card")
            }
            .padding(.horizontal, Tokens.Space.xl)
        }
        .onAppear { scrolled = selection }
        .onChange(of: scrolled) { _, page in
            if let page, page != selection { selection = page }
        }
        .onChange(of: selection) { _, picked in
            guard scrolled != picked else { return }
            withAnimation(reduceMotion ? nil : .timingCurve(Tokens.Easing.standard, duration: Tokens.Motion.quick)) {
                scrolled = picked
            }
        }
        .haptic(.selection, trigger: selection)
    }

    private var carousel: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: Tokens.Space.l) {
                ForEach(YouCardDesign.allCases) { design in
                    CardPreview(design: design, phase: phase(design), selected: design == selection)
                        .containerRelativeFrame(.horizontal)
                        .id(design)
                        .onAppear { load(design) }
                        .onTapGesture { selection = design }
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollPosition(id: $scrolled)
        .scrollIndicators(.hidden)
        .contentMargins(.horizontal, Tokens.Space.xxxl * 2, for: .scrollContent)
        .frame(height: 400)
    }
}

/// One design's card, or a placeholder of its shape while it is read.
private struct CardPreview: View {
    let design: YouCardDesign
    let phase: CardPreviewPhase
    let selected: Bool

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        frame
            .aspectRatio(design.aspectRatio, contentMode: .fit)
            .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
            .shadow(color: .black.opacity(selected ? 0.22 : 0.08), radius: selected ? 14 : 6, y: 4)
            .scaleEffect(selected || reduceMotion ? 1 : 0.92)
            .opacity(selected ? 1 : 0.7)
            .animation(.timingCurve(Tokens.Easing.standard, duration: Tokens.Motion.quick), value: selected)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(design.title) card")
            .accessibilityValue(status)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }

    @ViewBuilder
    private var frame: some View {
        switch phase {
        case let .ready(image):
            Image(uiImage: image).resizable().scaledToFit()
        case .loading:
            placeholder { ProgressView() }
        case let .failed(reason):
            placeholder {
                Label(reason, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(Tokens.Space.l)
            }
        }
    }

    private func placeholder(@ViewBuilder _ content: () -> some View) -> some View {
        Color(.secondarySystemGroupedBackground).overlay { content() }
    }

    private var status: String {
        switch phase {
        case .ready: design.blurb
        case .loading: "Loading"
        case let .failed(reason): reason
        }
    }
}
