import SwiftUI
import UserNotifications

/// Sheprd: the chats and terminals running in Sheprd on your
/// computers, with Live Activities on the lock screen. Each paired
/// computer keeps one live socket while the app is in front; launch draws
/// the cached state at once.
@main
struct SheprdRemoteApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private var model: AppModel { delegate.model }
    @Environment(\.scenePhase) private var phase

    private var activeBadges: [FleetSignals.ComputerBadge]? {
        guard phase == .active, model.pairingsLoaded, !model.fleet.demo else { return nil }
        return model.fleet.signals.badges
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                #if APP_INSTALL
                .modifier(InstallCheckAlert(verification: model.installVerification))
                #endif
                .environment(model)
                .modifier(AppLock())
                .modifier(Appearance())
                .browsesLinks(othersToSystem: true)
                .onOpenURL { url in
                    #if APP_INSTALL
                    if url.host == "install-check" || url.host == "tempo-install" {
                        model.installVerification.receive(url)
                        return
                    }
                    #endif
                    model.open(url)
                }
                .onChange(of: activeBadges, initial: true) { _, badges in
                    guard badges != nil else { return }
                    let defaults = UserDefaults(suiteName: "group.so.pen.herdr.remote")
                    UNUserNotificationCenter.current().setBadgeCount(model.fleet.signals.recordBadge(in: defaults))
                }
                .onChange(of: model.fleet.signals.recapItems) { _, _ in
                    if phase == .active { model.morning.collect(model.fleet) }
                }
                .onChange(of: phase, initial: true) { _, phase in
                    switch phase {
                    case .active:
                        model.tokens.refreshSharedTokens()
                        model.morning.state.resume(at: .now)
                        model.retryPairings()
                        model.fleet.activate()
                        model.morning.collect(model.fleet)
                        model.nearby.start()
                        model.announcements.refresh()
                        // Registering is idempotent: a computer that lost
                        // or never got this phone's tokens has them again.
                        Task { await model.tokens.sync() }
                        Task { await model.privateRelays.shareAll() }
                    case .background:
                        model.agents.relayRequest = nil
                        model.morning.leave(model.fleet)
                        model.fleet.deactivate()
                        model.nearby.stop()
                    default: break
                    }
                }
        }
        .environment(model)
        // A chat or terminal in a window of its own (iPad, Stage Manager).
        WindowGroup("Chat", for: Route.self) { $route in
            RouteWindow(route: route)
            .environment(model)
            .modifier(AppLock())
            .modifier(Appearance())
            .browsesLinks(othersToSystem: true)
        }
        .environment(model)
    }
}

/// A chat, terminal, workspace, or changes in a window of its own. What
/// opens from it, such as a `ScreenLink` tapped in its chat, pushes onto its
/// own stack (`windowRoutes`), as no root view there reads the app's
/// pending routes.
private struct RouteWindow: View {
    let route: Route?
    @State private var path: [Route] = []
    @State private var jumps = ChatJumps()

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                switch route {
                case let .linkedChat(key, thread)?: ChatScreen(key: key, title: "Sheprd chat", expectedThread: thread)
                case let .chat(key, title)?: ChatScreen(key: key, title: title)
                case let .term(key, title)?: TerminalScreen(key: key, title: title)
                case let .workspace(key)?: WorkspaceScreen(key: key)
                case let .worktrees(key)?: WorktreesScreen(key: key)
                case let .changes(key)?: ChangesScreen(key: key)
                case let .browser(key, title)?: ServedBrowserScreen(key: key, title: title)
                case let .library(query)?: LibraryScreen(query: query)
                case nil: ContentUnavailableView("Nothing to show", systemImage: "questionmark.bubble")
                }
            }
            .withRoutes()
        }
        .environment(jumps)
        .environment(\.windowRoutes, WindowRoutes { path.append($0) })
    }
}
