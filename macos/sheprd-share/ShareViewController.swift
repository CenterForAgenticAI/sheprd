import AppKit
import Foundation
import Observation
import SwiftUI
import UniformTypeIdentifiers

@objc(ShareViewController)
final class ShareViewController: NSViewController {
    private var model: MacShareModel?

    override func loadView() {
        let items = extensionContext?.inputItems as? [NSExtensionItem] ?? []
        let shareModel = MacShareModel(items: items) { [weak self] sent in
            if sent {
                self?.extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
            } else {
                self?.extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
            }
        }
        self.model = shareModel
        let hosting = NSHostingView(rootView: MacShareView(model: shareModel))
        hosting.frame = NSRect(x: 0, y: 0, width: 468, height: 620)
        self.view = hosting
        self.preferredContentSize = NSSize(width: 468, height: 620)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let model else { return }
        Task {
            await model.load()
        }
    }
}

enum ShareDestinationMode: String, CaseIterable, Hashable {
    case worktree
    case existingChat

    var title: String {
        switch self {
        case .worktree: "Worktree"
        case .existingChat: "Existing Chat"
        }
    }
}

enum WorktreeChoiceMode: String, CaseIterable, Hashable {
    case createNew = "new"
    case chooseExisting = "existing"

    var title: String {
        switch self {
        case .createNew: "Create New"
        case .chooseExisting: "Choose Existing"
        }
    }
}

struct SharedScreenshot: Identifiable {
    let id = UUID()
    let image: NSImage
    let label: String
}

@MainActor
@Observable
final class MacShareModel {
    var mode: ShareDestinationMode = .worktree
    var worktreeMode: WorktreeChoiceMode = .createNew
    var screenshots: [SharedScreenshot] = []
    var prompt: String = ""
    var catalog: ShareCatalog = ShareCatalog()
    var loadingCatalog = true
    var loadingSharedItems = false
    var liveConnected = false

    // Target selections (Worktree)
    static let customProjectTag = "__sheprd_custom_project__"
    var selectedHostId: String = ""
    var selectedProjectPath: String = ""
    var customProjectPath: String = ""
    var usingCustomProject: Bool = false
    var selectedWorktreeId: String = ""
    var worktreeQuery: String = ""
    var branch: String = BranchProposal.generate()
    var title: String = ""
    var selectedAgentId: String = "claude"
    var selectedModelId: String = ""
    var selectedThoughtId: String = ""
    var selectedModeId: String = ""
    var autoAccept: Bool = false
    var showAdvanced: Bool = false

    // Tracks explicit user picks so live catalog arrival never clobbers "Agent Default" ("").
    private var userPickedModel = false
    private var userPickedThought = false
    private var userPickedMode = false

    // Target selection (Existing Chat)
    var selectedChatId: String = ""

    // Submission state
    var sending = false
    var statusText: String?
    var problem: String?

    private let items: [NSExtensionItem]
    private let finish: (Bool) -> Void
    private let defaults = UserDefaults.standard

    init(items: [NSExtensionItem], finish: @escaping (Bool) -> Void) {
        self.items = items
        self.finish = finish
        self.loadingSharedItems = !items.isEmpty
        self.selectedHostId = defaults.string(forKey: "sheprd.share.host") ?? ""
        self.selectedProjectPath = defaults.string(forKey: "sheprd.share.project") ?? ""
        self.worktreeMode = WorktreeChoiceMode(rawValue: defaults.string(forKey: "sheprd.share.worktreeMode") ?? "") ?? .createNew
        self.selectedWorktreeId = defaults.string(forKey: "sheprd.share.worktree") ?? ""
        self.selectedAgentId = defaults.string(forKey: "sheprd.share.agent") ?? "claude"
        self.selectedModelId = defaults.string(forKey: "sheprd.share.model") ?? ""
        self.selectedThoughtId = defaults.string(forKey: "sheprd.share.thought") ?? ""
        self.selectedModeId = defaults.string(forKey: "sheprd.share.mode") ?? ""
        self.autoAccept = defaults.bool(forKey: "sheprd.share.autoAccept")
    }

    var selectedHost: ShareHost? {
        catalog.hosts.first { $0.id == selectedHostId } ?? catalog.hosts.first
    }

    var projects: [ShareProject] {
        selectedHost?.projects ?? []
    }

    var worktrees: [ShareWorktree] {
        selectedHost?.worktrees ?? []
    }

    var filteredWorktrees: [ShareWorktree] {
        worktrees.filter { $0.matches(query: worktreeQuery) }
    }

    var selectedWorktree: ShareWorktree? {
        worktrees.first { $0.id == selectedWorktreeId }
    }

    var agents: [ShareAgent] {
        selectedHost?.agents ?? []
    }

    var selectedAgent: ShareAgent? {
        agents.first { $0.id == selectedAgentId } ?? agents.first
    }

    var selectedChat: ShareChat? {
        catalog.chats.first { $0.id == selectedChatId } ?? catalog.chats.first
    }

    var effectiveProjectPath: String {
        if usingCustomProject || projects.isEmpty {
            return customProjectPath.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return selectedProjectPath
    }

    var projectPickerSelection: String {
        usingCustomProject ? Self.customProjectTag : selectedProjectPath
    }

    var canSend: Bool {
        guard !sending, !loadingSharedItems else { return false }
        let hasContent = !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !screenshots.isEmpty
        guard hasContent else { return false }
        switch mode {
        case .worktree:
            guard selectedHost != nil, !selectedAgentId.isEmpty else { return false }
            switch worktreeMode {
            case .createNew:
                return !effectiveProjectPath.isEmpty
            case .chooseExisting:
                return selectedWorktree != nil
            }
        case .existingChat:
            return selectedChat != nil
        }
    }

    func load() async {
        // 1. Show cached catalog immediately (<5ms) so the form is usable right away.
        if let cached = SheprdBridge.loadCachedCatalog() {
            applyCatalog(cached)
        }
        // 2. Load shared screenshots, URLs, and text + fetch live catalog concurrently.
        async let extracted: Void = loadSharedItems()
        async let liveFetch: ShareCatalog? = try? await SheprdBridge.fetchLiveCatalog()
        await extracted
        loadingSharedItems = false
        if let live = await liveFetch {
            liveConnected = true
            applyCatalog(live)
        }
        loadingCatalog = false
    }

    func selectHost(_ hostId: String) {
        guard selectedHostId != hostId else { return }
        selectedHostId = hostId
        usingCustomProject = false
        customProjectPath = ""
        worktreeQuery = ""
        defaults.set(hostId, forKey: "sheprd.share.host")
        reconcileHostDefaults()
    }

    func selectWorktreeMode(_ choice: WorktreeChoiceMode) {
        guard worktreeMode != choice else { return }
        worktreeMode = choice
        defaults.set(choice.rawValue, forKey: "sheprd.share.worktreeMode")
        reconcileHostDefaults()
    }

    func selectWorktree(_ worktreeId: String) {
        selectedWorktreeId = worktreeId
        defaults.set(worktreeId, forKey: "sheprd.share.worktree")
    }

    func selectProject(_ path: String) {
        if path == Self.customProjectTag {
            usingCustomProject = true
            if customProjectPath.isEmpty {
                customProjectPath = selectedProjectPath
            }
            return
        }
        usingCustomProject = false
        selectedProjectPath = path
        customProjectPath = ""
        defaults.set(path, forKey: "sheprd.share.project")
    }

    func selectAgent(_ agentId: String) {
        selectedAgentId = agentId
        userPickedModel = false
        userPickedThought = false
        userPickedMode = false
        defaults.set(agentId, forKey: "sheprd.share.agent")
        reconcileAgentDefaults()
    }

    func selectModel(_ modelId: String) {
        selectedModelId = modelId
        userPickedModel = true
        defaults.set(modelId, forKey: "sheprd.share.model")
    }

    func selectThought(_ thoughtId: String) {
        selectedThoughtId = thoughtId
        userPickedThought = true
        defaults.set(thoughtId, forKey: "sheprd.share.thought")
    }

    func selectMode(_ modeId: String) {
        selectedModeId = modeId
        userPickedMode = true
        defaults.set(modeId, forKey: "sheprd.share.mode")
    }

    func removeScreenshot(_ id: UUID) {
        screenshots.removeAll { $0.id == id }
    }

    func cancel() {
        finish(false)
    }

    func send() {
        guard canSend else { return }
        sending = true
        problem = nil
        statusText = switch mode {
        case .worktree:
            worktreeMode == .createNew ? "Creating worktree & starting agent…" : "Starting agent in worktree…"
        case .existingChat:
            "Sending to chat…"
        }
        defaults.set(autoAccept, forKey: "sheprd.share.autoAccept")

        let trimmedPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        let images = screenshots.map(\.image)

        let target: DispatchTarget
        switch mode {
        case .worktree:
            guard let host = selectedHost else {
                sending = false
                return
            }
            let agent = selectedAgent
            switch worktreeMode {
            case .createNew:
                let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
                target = .newWorktree(
                    hostId: host.id,
                    projectPath: effectiveProjectPath,
                    branch: branch.trimmingCharacters(in: .whitespacesAndNewlines),
                    title: trimmedTitle.isEmpty ? nil : trimmedTitle,
                    agent: agent?.id ?? selectedAgentId,
                    model: selectedModelId.isEmpty ? nil : selectedModelId,
                    modelOption: agent?.modelOption,
                    thoughtLevel: selectedThoughtId.isEmpty ? nil : selectedThoughtId,
                    thoughtOption: agent?.thoughtOption,
                    mode: selectedModeId.isEmpty ? nil : selectedModeId,
                    modeOption: agent?.modeOption,
                    autoAccept: autoAccept
                )
            case .chooseExisting:
                guard let worktree = selectedWorktree else {
                    sending = false
                    return
                }
                target = .existingWorktree(
                    hostId: host.id,
                    workspaceId: worktree.id,
                    agent: agent?.id ?? selectedAgentId,
                    model: selectedModelId.isEmpty ? nil : selectedModelId,
                    modelOption: agent?.modelOption,
                    thoughtLevel: selectedThoughtId.isEmpty ? nil : selectedThoughtId,
                    thoughtOption: agent?.thoughtOption,
                    mode: selectedModeId.isEmpty ? nil : selectedModeId,
                    modeOption: agent?.modeOption,
                    autoAccept: autoAccept
                )
            }
        case .existingChat:
            guard let chat = selectedChat else {
                sending = false
                return
            }
            target = .existingChat(hostId: chat.hostId, paneId: chat.paneId)
        }

        Task {
            do {
                let stagedPaths = try await SheprdBridge.stageImages(images)
                let request = DispatchRequest(
                    target: target,
                    prompt: trimmedPrompt,
                    attachments: stagedPaths,
                    focus: true
                )
                statusText = try await SheprdBridge.dispatch(request)
                finish(true)
            } catch {
                problem = error.localizedDescription
                statusText = nil
                sending = false
            }
        }
    }

    private func applyCatalog(_ loaded: ShareCatalog) {
        catalog = loaded
        if selectedHostId.isEmpty || !loaded.hosts.contains(where: { $0.id == selectedHostId }) {
            selectedHostId = loaded.selectedHostId
                ?? loaded.hosts.first(where: \.online)?.id
                ?? loaded.hosts.first?.id
                ?? ""
        }
        if selectedChatId.isEmpty || !loaded.chats.contains(where: { $0.id == selectedChatId }) {
            selectedChatId = loaded.chats.first?.id ?? ""
        }
        reconcileHostDefaults()
    }

    private func reconcileHostDefaults() {
        guard let host = selectedHost else { return }
        if selectedProjectPath.isEmpty || !host.projects.contains(where: { $0.path == selectedProjectPath }) {
            selectedProjectPath = host.projects.first?.path ?? ""
        }
        if selectedWorktreeId.isEmpty || !host.worktrees.contains(where: { $0.id == selectedWorktreeId }) {
            selectedWorktreeId = host.worktrees.first?.id ?? ""
        }
        if !host.agents.contains(where: { $0.id == selectedAgentId }) {
            selectedAgentId = catalog.defaultAgent.flatMap { preferred in
                host.agents.first { $0.id == preferred }?.id
            } ?? host.agents.first?.id ?? "claude"
        }
        reconcileAgentDefaults()
    }

    private func reconcileAgentDefaults() {
        guard let agent = selectedAgent else {
            selectedModelId = ""
            selectedThoughtId = ""
            selectedModeId = ""
            return
        }
        if !userPickedModel && !agent.models.contains(where: { $0.id == selectedModelId }) {
            selectedModelId = agent.defaultModel ?? agent.models.first?.id ?? ""
        } else if !selectedModelId.isEmpty && !agent.models.contains(where: { $0.id == selectedModelId }) {
            selectedModelId = ""
        }
        if !userPickedThought && !agent.thoughtLevels.contains(where: { $0.id == selectedThoughtId }) {
            selectedThoughtId = agent.defaultThought ?? agent.thoughtLevels.first?.id ?? ""
        } else if !selectedThoughtId.isEmpty && !agent.thoughtLevels.contains(where: { $0.id == selectedThoughtId }) {
            selectedThoughtId = ""
        }
        if !userPickedMode && !agent.modes.contains(where: { $0.id == selectedModeId }) {
            selectedModeId = agent.defaultMode ?? agent.modes.first?.id ?? ""
        } else if !selectedModeId.isEmpty && !agent.modes.contains(where: { $0.id == selectedModeId }) {
            selectedModeId = ""
        }
    }

    private func loadSharedItems() async {
        var textParts: [String] = []
        var loadedImages: [SharedScreenshot] = []

        for item in items {
            for provider in item.attachments ?? [] {
                if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier), loadedImages.count < 4,
                   let image = await loadImage(from: provider, typeIdentifier: UTType.image.identifier) {
                    loadedImages.append(SharedScreenshot(image: image, label: "Screenshot \(loadedImages.count + 1)"))
                    continue
                }
                if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier), loadedImages.count < 4,
                   let url = await loadURL(from: provider, typeIdentifier: UTType.fileURL.identifier),
                   let image = NSImage(contentsOf: url) {
                    loadedImages.append(SharedScreenshot(image: image, label: url.lastPathComponent))
                    continue
                }
                if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
                   let url = await loadURL(from: provider, typeIdentifier: UTType.url.identifier),
                   !url.isFileURL {
                    textParts.append(url.absoluteString)
                } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
                          let text = await loadString(from: provider, typeIdentifier: UTType.plainText.identifier) {
                    textParts.append(text)
                }
            }
            if textParts.isEmpty,
               let contentText = item.attributedContentText?.string.trimmingCharacters(in: .whitespacesAndNewlines),
               !contentText.isEmpty {
                textParts.append(contentText)
            }
        }
        screenshots = loadedImages
        if prompt.isEmpty && !textParts.isEmpty {
            prompt = textParts.joined(separator: "\n")
        }
    }

    private func loadImage(from provider: NSItemProvider, typeIdentifier: String) async -> NSImage? {
        await withCheckedContinuation { continuation in
            provider.loadItem(forTypeIdentifier: typeIdentifier, options: nil) { item, _ in
                let result: NSImage?
                switch item {
                case let image as NSImage:
                    result = image
                case let data as Data:
                    result = NSImage(data: data)
                case let url as URL:
                    result = NSImage(contentsOf: url)
                default:
                    result = nil
                }
                continuation.resume(returning: result)
            }
        }
    }

    private func loadURL(from provider: NSItemProvider, typeIdentifier: String) async -> URL? {
        await withCheckedContinuation { continuation in
            provider.loadItem(forTypeIdentifier: typeIdentifier, options: nil) { item, _ in
                switch item {
                case let url as URL:
                    continuation.resume(returning: url)
                case let data as Data:
                    continuation.resume(returning: URL(dataRepresentation: data, relativeTo: nil))
                default:
                    continuation.resume(returning: nil)
                }
            }
        }
    }

    private func loadString(from provider: NSItemProvider, typeIdentifier: String) async -> String? {
        await withCheckedContinuation { continuation in
            provider.loadItem(forTypeIdentifier: typeIdentifier, options: nil) { item, _ in
                continuation.resume(returning: item as? String)
            }
        }
    }
}
