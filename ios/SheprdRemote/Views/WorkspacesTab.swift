import SheprdRemoteCore
import SwiftUI

/// One workspace of one computer, which the Workspaces tab opens.
struct WorkspaceKey: Codable, Hashable, Identifiable {
    let device: String
    let workspace: String

    var id: Self { self }
}

/// How a chat screen's Space pill opens its workspace.
enum WorkspaceDestination: Sendable {
    /// Separate window or stack with `.withRoutes()`: push the workspace route
    /// onto the current `NavigationStack`.
    case push
    /// Main window (Home tab or iPad split): route through `model.pendingWorkspace`.
    case pending
    /// Already pushed directly from `WorkspaceScreen`: dismissing returns there.
    case dismiss
}

extension EnvironmentValues {
    /// How a tab's Space pill navigates to its workspace.
    @Entry var workspaceDestination = WorkspaceDestination.push
}

/// The Workspaces tab, laid out like Sheprd's sidebar: every computer
/// with its load, then its repositories, each with its own checkout and
/// its linked worktrees. A computer running more than one Herdr session
/// lists its repositories under each session's name. A workspace opens on
/// a screen of its own with its tabs (`WorkspaceScreen`). Search covers
/// workspaces, chats, their messages, and terminals on every computer,
/// collapsed or not.
///
/// With many computers the list gets long, so each collapses to its header,
/// all of them at once from the toolbar, and a long list gets a section
/// index on its edge, as Contacts has.
struct WorkspacesTab: View {
    @Environment(AppModel.self) private var model
    @Environment(WindowState.self) private var window: WindowState?
    /// Shared with the iPad sidebar's Chats tab, so one search follows
    /// the person across both.
    @Binding var query: String
    /// A workspace opened by tapping a row in the UIKit table.
    @State private var openedWorkspace: WorkspaceKey?
    /// The computer whose page is open from its header menu.
    @State private var details: String?
    @State private var forgetting: Computer?
    /// What the table shows, as the toolbar needs it: updated only when a
    /// value changes so live fleet reports never rebuild this view tree.
    @State private var summary = WorkspacesSummary()

    var body: some View {
        Group {
            if query.isEmpty { list } else { SearchResults(query: query) }
        }
        // The rows' pull request badges; the lists have a tab of their own.
        .gitHubRefresh(showsLists: false)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Workspaces, chats, terminals")
        // No title, as Home and Settings have none; the search names it.
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(for: WorkspaceKey.self) { WorkspaceScreen(key: $0).makesRoomForConnectionToast() }
        .navigationDestination(item: $openedWorkspace) { WorkspaceScreen(key: $0).makesRoomForConnectionToast() }
        .navigationDestination(item: $details) { ComputerScreen(device: $0).makesRoomForConnectionToast() }
        .onChange(of: model.pendingComputer, initial: true) { _, device in
            guard let device else { return }
            details = device
            model.pendingComputer = nil
        }
        .forgetConfirmation($forgetting)
        #if DEBUG
        .task { if UserDefaults.standard.bool(forKey: "openComputer") { details = model.computers.first?.device } }
        #endif
        .toolbar {
            if query.isEmpty, summary.showsTagFilter {
                ToolbarItem(placement: .topBarLeading) { TagFilterMenu() }
            }
            if query.isEmpty, summary.machineIDs.count > 1 {
                ToolbarItem(placement: .topBarTrailing) {
                    let shown = summary.machineIDs
                    let folded = model.collapsed.computers.allCollapsed(shown)
                    Button(
                        folded ? "Expand All" : "Collapse All",
                        systemImage: folded ? "rectangle.expand.vertical" : "rectangle.compress.vertical"
                    ) {
                        withAnimation(.snappy) { model.collapsed.computers.toggleAll(shown) }
                    }
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button("New Workspace", systemImage: "plus") { model.creating = .workspace(device: nil) }
                    .disabled(!summary.hasMachines)
            }
        }
    }

    @State private var deployingServer = false

    private var list: some View {
        WorkspacesTable(
            model: model,
            summary: summary,
            actions: WorkspacesListController.Actions(
                openWorkspace: { openedWorkspace = $0 },
                openDetails: { details = $0 },
                forget: { forgetting = $0 },
                pairAgain: { window?.pairing = true },
                openServerDeploy: { deployingServer = true },
                dismissFailedDeploy: { model.serverDeploy.dismissFailedDeploy() }
            )
        )
        .equatable()
        .ignoresSafeArea()
        .nearbyBanner()
        .overlay {
            if summary.isEmpty {
                ContentUnavailableView {
                    Label("No computers yet", systemImage: "desktopcomputer")
                } description: {
                    Text("Deploy a Sheprd server on DigitalOcean right from your phone, or pair an existing computer from Home.")
                } actions: {
                    Button {
                        deployingServer = true
                    } label: {
                        Label("Deploy a Sheprd Server", systemImage: "bolt.horizontal.circle.fill")
                    }
                    .buttonStyle(.glassProminent)
                }
            }
        }
        .sheet(isPresented: $deployingServer) {
            ServerDeployView()
        }
    }
}

/// Workspaces' UIKit list (`WorkspacesListController`) in SwiftUI.
/// `Equatable` keeps SwiftUI from updating the controller on unrelated
/// parent redraws; the controller follows the model itself via `ModelFollower`.
private struct WorkspacesTable: UIViewControllerRepresentable, Equatable {
    let model: AppModel
    let summary: WorkspacesSummary
    let actions: WorkspacesListController.Actions

    nonisolated static func == (lhs: WorkspacesTable, rhs: WorkspacesTable) -> Bool { true }

    func makeUIViewController(context: Context) -> WorkspacesListController {
        let controller = WorkspacesListController(model: model)
        controller.summary = summary
        controller.actions = actions
        controller.loadViewIfNeeded()
        return controller
    }

    func updateUIViewController(_ controller: WorkspacesListController, context: Context) {
        controller.summary = summary
        controller.actions = actions
    }
}

/// Where the phone stands with a computer, after its name.
struct MachineStatus: View {
    var machine: Fleet.Machine

    var body: some View {
        switch machine.presentedStatus {
        case .online:
            HStack(spacing: 6) {
                if let waiting = machine.home?.waiting, waiting > 0 {
                    Text(waiting == 1 ? "1 needs you" : "\(waiting) need you").font(.caption.weight(.semibold)).foregroundStyle(.white)
                        // Squeezed by a long name, the pill broke "need you"
                        // across two lines; the name truncates instead.
                        .fixedSize()
                        .padding(.horizontal, 8).padding(.vertical, 2).background(Home.AgentStatus.blocked.color, in: .capsule)
                }
                Circle().fill(.green).frame(width: 8, height: 8).accessibilityLabel("Connected")
            }
        case .connecting:
            ProgressView().controlSize(.small)
        case .relayBanned:
            Label("Relay ban", systemImage: "nosign").font(.caption).foregroundStyle(.red)
        case .offline:
            Image(systemName: "wifi.slash").foregroundStyle(.secondary).accessibilityLabel("Offline")
        case .revoked:
            Image(systemName: "exclamationmark.triangle").foregroundStyle(.red).accessibilityLabel("Unpaired")
        case .outdated:
            Image(systemName: "arrow.up.circle").foregroundStyle(.orange).accessibilityLabel("Needs a newer Sheprd")
        }
    }
}

/// A share of the computer in use, as Sheprd's host rows draw it.
struct LoadGauge: View {
    var label: String
    var percent: Int

    var body: some View {
        HStack(spacing: 5) {
            Text(label).font(.caption2.weight(.semibold))
            Capsule().fill(.quaternary).frame(width: 34, height: 5)
                .overlay(alignment: .leading) {
                    Capsule().fill(percent >= 80 ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
                        .frame(width: 34 * CGFloat(min(max(percent, 0), 100)) / 100, height: 5)
                }
            Text("\(percent)%").font(.caption2.monospacedDigit())
        }
        // The row shares its width with the workspace count: without this
        // the row squeezes these texts until "CPU" breaks across two lines.
        .fixedSize(horizontal: true, vertical: false)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(label) \(percent) percent")
    }
}

/// A repository's initial on a tile, in a color its name picks.
struct RepositoryAvatar: View {
    var label: String
    var size: CGFloat = 20

    private static let tints: [Color] = [.green, .orange, .blue, .purple, .pink, .teal, .indigo, .brown]

    /// The color `label` picks, here and on tag pills.
    static func tint(_ label: String) -> Color {
        tints[label.unicodeScalars.reduce(0) { $0 &+ Int($1.value) } % tints.count]
    }

    var body: some View {
        Text(label.first.map { String($0).uppercased() } ?? "?")
            .font(.system(size: size * 0.55, weight: .bold, design: .rounded))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Self.tint(label).gradient, in: .rect(cornerRadius: size * 0.3))
            .accessibilityHidden(true)
    }
}

/// A workspace in its repository's section: the checkout's branch, or the
/// worktree's name, its agents, and its pull request.
struct WorkspaceRow: View {
    var workspace: Home.Workspace
    var repositoryLabel: String

    var body: some View {
        HStack(spacing: 10) {
            WorkspaceMark(workspace: workspace)
            VStack(alignment: .leading, spacing: 1) {
                if let branch = ownBranch {
                    Text(branch).font(.body.monospaced()).lineLimit(1).truncationMode(.middle)
                } else {
                    Text(workspace.label).lineLimit(1)
                }
                if let counts { Text(counts).font(.caption).foregroundStyle(.secondary) }
            }
            Spacer(minLength: 4)
            if workspace.uncommitted == true { UncommittedMark() }
            WorkspacePullRequestBadge(workspace: workspace)
        }
    }

    /// A repository's own checkout named after it shows its branch, as the
    /// desktop shows `main` under the repository.
    private var ownBranch: String? {
        guard workspace.worktree?.linked != true, workspace.label == repositoryLabel else { return nil }
        return workspace.branch
    }

    private var counts: String? {
        let agents = workspace.chats.count + workspace.terminals.filter { $0.agent != nil }.count
        guard agents > 0 else { return nil }
        let shells = workspace.terminals.filter { $0.agent == nil }.count
        let text = agents == 1 ? "1 agent" : "\(agents) agents"
        return switch shells {
        case 0: text
        case 1: "\(text) · 1 terminal"
        default: "\(text) · \(shells) terminals"
        }
    }
}

/// A workspace's most pressing agent, as the desktop's sidebar marks it:
/// in its colors (`Home.AgentStatus.color`): a dot when it needs you or
/// finished, an orbit while it works, a ring when idle.
struct WorkspaceMark: View {
    var workspace: Home.Workspace

    var body: some View {
        Group {
            if workspace.asking {
                Circle().fill(Home.AgentStatus.blocked.color).accessibilityLabel("Needs you")
            } else {
                switch workspace.status {
                case .blocked:
                    Circle().fill(Home.AgentStatus.blocked.color).accessibilityLabel("Needs you")
                case .working:
                    WorkingOrbit()
                case .done:
                    Circle().fill(Home.AgentStatus.done.color).accessibilityLabel("Done")
                case .idle:
                    Circle().strokeBorder(Home.AgentStatus.idle.color, lineWidth: 1.5).accessibilityLabel("Idle")
                case .unknown, nil:
                    Circle().strokeBorder(.tertiary, lineWidth: 1.5).accessibilityHidden(true)
                }
            }
        }
        .frame(width: 10, height: 10)
    }
}

/// What a workspace's row says of its pull request: the one it has, or that
/// its commits still need one.
struct WorkspacePullRequestBadge: View {
    var workspace: Home.Workspace

    /// Whether this workspace has a pull request or unopened-commits badge to draw.
    @MainActor
    static func shows(for workspace: Home.Workspace) -> Bool {
        GitHubDirect.shared.badge(for: workspace) != nil || workspace.unopenedCommits != nil
    }

    var body: some View {
        // GitHub's own answer when the phone read it, else the computer's.
        if let pullRequest = GitHubDirect.shared.badge(for: workspace) {
            PullRequestPill(pullRequest: pullRequest)
        } else if let commits = workspace.unopenedCommits {
            UnopenedPill(commits: commits)
        }
    }
}

/// Commits on a branch with no pull request yet, in the number's place and
/// the color Sheprd's sidebar gives it.
struct UnopenedPill: View {
    var commits: Int

    var body: some View {
        Text(verbatim: "+PR")
            .font(.caption.weight(.semibold).monospacedDigit())
            .foregroundStyle(.yellow)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(Color.yellow.opacity(0.15), in: .capsule)
            .accessibilityLabel(commits == 1 ? "1 commit, no pull request" : "\(commits) commits, no pull request")
    }
}

/// Uncommitted changes in a checkout: the pencil in a yellow square that
/// Sheprd's sidebar draws.
struct UncommittedMark: View {
    var size: CGFloat = 20

    var body: some View {
        Image(systemName: "pencil").font(.system(size: size * 0.55, weight: .semibold))
            .foregroundStyle(.yellow)
            .frame(width: size, height: size)
            .background(Color.yellow.opacity(0.15), in: .rect(cornerRadius: size * 0.28))
            .overlay(RoundedRectangle(cornerRadius: size * 0.28).strokeBorder(Color.yellow.opacity(0.55), lineWidth: 1))
            .accessibilityLabel("Uncommitted changes")
    }
}

/// A pull request's number, colored as Sheprd colors its state.
struct PullRequestPill: View {
    var pullRequest: Home.PullRequest

    var body: some View {
        let color = pullRequest.tone.color
        Text(verbatim: "#\(pullRequest.number)")
            .font(.caption.weight(.semibold).monospacedDigit())
            .foregroundStyle(color)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(color.opacity(0.15), in: .capsule)
            .accessibilityLabel("Pull request \(pullRequest.number), \(pullRequest.tone.label)")
    }
}

extension Home.PullRequest.Tone {
    var color: Color {
        switch self {
        case .attention: .red
        case .held: .orange
        case .merged: .purple
        case .queued: .brown
        case .ready: .green
        case .waiting: .yellow
        case .other: .secondary
        }
    }

    /// The state as an icon; `label` says it to VoiceOver.
    var symbol: String {
        switch self {
        case .attention: "xmark.circle.fill"
        case .held: "exclamationmark.triangle.fill"
        case .merged: "arrow.triangle.merge"
        case .queued: "hourglass.circle.fill"
        case .ready: "checkmark.circle.fill"
        case .waiting: "clock.fill"
        case .other: "pencil.circle.fill"
        }
    }

    var label: String {
        switch self {
        case .attention: "needs attention"
        case .held: "blocked or behind"
        case .merged: "merged"
        case .queued: "queued to merge"
        case .ready: "ready to merge"
        case .waiting: "checks or review pending"
        case .other: "draft"
        }
    }
}
