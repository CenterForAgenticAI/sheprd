import SheprdRemoteCore
import SwiftUI

/// Isolated overlay for the floating session title ribbon and pinned prompt so
/// scroll-driven visibility flips never rebuild `ChatDocument` or resize
/// `table.adjustedContentInset`.
struct ChatTopChromeOverlay: View {
    @Environment(AppModel.self) private var model
    @AppStorage(RibbonRole.key) private var offersRoles = false
    let chrome: ChatChromeState
    let observer: ChatScreenObserver
    let title: String
    let subtitle: String
    let refreshing: Bool
    let favorite: FavoriteTarget?
    let canOpenSession: Bool
    let promptsOnly: Bool
    let openSession: () -> Void
    let goToFirst: (EntryId) -> Void
    let toggleFavorite: () -> Void
    let pickRole: (RoleBrief?) -> Void
    let device: String
    let activeMachine: Home.Machine?
    @Binding var showingMachine: Bool
    @Binding var expandedMachine: Bool
    let machineStream: LiveMachineStream
    @Binding var panelOpen: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let barsVisible = !chrome.topBarsHidden && !chrome.typing
        // The panel under the title has the whole prompts: a brief's title
        // is its goal, and the panel shows all of it.
        let ribbon = chrome.ribbon(title: title)
        // Keep the active turn's sticky prompt available across turns and scroll
        // directions so a single tap jumps back to the start of the current response.
        let stickyPrompt = (!promptsOnly && !panelOpen && !chrome.typing) ? chrome.stickyPrompt : nil
        VStack(spacing: 6) {
            if barsVisible {
                Group {
                    if let ribbon {
                        PromptTitleRibbon(
                            title: ribbon.title,
                            namesFirst: ribbon.namesFirst,
                            subtitle: subtitle,
                            role: ribbonRole,
                            prompt: ribbon.latest.full,
                            first: ribbon.first?.full,
                            open: panelOpen,
                            favorite: favorite?.favorite,
                            toggle: { setPanel(open: !panelOpen) },
                            reveal: {
                                setPanel(open: false)
                                chrome.scrollToPrompt(ribbon.latest.id, animated: !reduceMotion)
                            },
                            revealFirst: chrome.firstPromptLoaded ? ribbon.first.map(leaveForFirst) : nil,
                            openSession: canOpenSession ? {
                                setPanel(open: false)
                                openSession()
                            } : nil,
                            toggleFavorite: toggleFavorite
                        )
                    } else {
                        ChatTitleRibbon(
                            title: title,
                            subtitle: subtitle,
                            role: ribbonRole,
                            favorite: favorite,
                            canOpenSession: canOpenSession,
                            openSession: openSession,
                            toggleFavorite: toggleFavorite
                        )
                    }
                }
                .transition(reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
            }

            if refreshing { ChatLinkBanner.refreshIndicator }

            if showingMachine, !expandedMachine, let machine = activeMachine {
                LiveMachineBanner(
                    device: device,
                    machine: machine,
                    stream: machineStream,
                    onExpand: { expandedMachine = true },
                    onClose: { withAnimation(.snappy) { showingMachine = false } }
                )
                .frame(maxWidth: ChatDocument.readableWidth)
                .transition(.move(edge: .top).combined(with: .opacity))
            }

            if let stickyPrompt {
                PinnedPrompt(text: stickyPrompt.text) {
                    chrome.scrollToPrompt(stickyPrompt.turnId, animated: !reduceMotion)
                }
                .padding(.top, barsVisible ? 0 : 4)
                .transition(reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
            }
        }
        // At the latest turn the table can extend under the floating title.
        // Give the spinner a clear strip without intercepting scroll gestures.
        .frame(maxWidth: .infinity)
        .background {
            if refreshing { Color(uiColor: .systemBackground).allowsHitTesting(false) }
        }
        .animation(reduceMotion ? .easeOut(duration: Tokens.Motion.quick) : .snappy(duration: Tokens.Motion.quick), value: barsVisible)
        .animation(reduceMotion ? .easeOut(duration: Tokens.Motion.quick) : .snappy(duration: Tokens.Motion.quick), value: stickyPrompt != nil)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background {
            if panelOpen {
                PromptPanelScrim { setPanel(open: false) }
            }
        }
        .onChange(of: barsVisible && ribbon != nil) { _, shown in
            if !shown { panelOpen = false }
        }
        .sheet(isPresented: Binding(get: { observer.pickingRole }, set: { observer.pickingRole = $0 })) {
            RoleSheet(current: observer.role?.role, enabled: offersRoles, load: {
                try await model.fleet.call(device) { client, token in try await client.roles(bearer: token) }
            }, pick: pickRole)
            .presentationDetents([.medium, .large])
        }
    }

    /// The badge starting the title, only while the chat is in a role: the
    /// session sheet picks the first.
    private var ribbonRole: RibbonRole? {
        guard let held = observer.role, let role = held.role else { return nil }
        return RibbonRole(role: role, pick: held.canPick ? { observer.pickingRole = true } : nil)
    }

    /// What "Go to first prompt" does: closes the panel and goes there.
    private func leaveForFirst(_ first: ChatTitle.Prompt) -> () -> Void {
        return {
            setPanel(open: false)
            goToFirst(first.id)
        }
    }

    private func setPanel(open: Bool) {
        withAnimation(PromptTitleRibbon.motion(opening: open, reduceMotion: reduceMotion)) {
            panelOpen = open
        }
    }
}
