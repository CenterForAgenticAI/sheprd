chat-rail-context = Context
chat-rail-sections = Sections
# Pull requests the agent worked on or read that are not the one of the
# branch the chat's checkout has out.
chat-rail-mentioned = Mentioned
chat-rail-worktree-panels = Worktree panels
chat-rail-automations = Automations
chat-rail-automations-attached-heading = On this tab
chat-rail-automations-scheduled-heading = Scheduled
chat-rail-automations-this-tab = this tab
chat-rail-automations-this-worktree = this worktree
chat-rail-automations-all-prs = all PRs
chat-rail-automations-scope-agent = agent
chat-rail-automations-scope-worktree = worktree
chat-rail-automations-scope-pr = PR
chat-rail-automations-scope-global = global
chat-rail-automations-running = { $count } running
chat-rail-automations-paused = paused
chat-rail-automations-starting = starting
chat-rail-automations-running-state = running
chat-rail-automations-passed = passed
chat-rail-automations-prompted = prompted
chat-rail-automations-failed = failed
chat-rail-automations-step = { $current }/{ $total }
chat-rail-agent-panels = Agent panels
chat-rail-source-agent = agent
chat-rail-source-worktree = worktree
chat-rail-source-automation = automation
chat-rail-drag-hint = Drag titles to reorder
chat-rail-reset-order = Reset order
chat-rail-empty-title = Waiting for context
chat-rail-empty-body = Pull requests, automations, worktree panels, agent panels, TODOs, shells, and changed files appear here. Drag section titles to reorder.
chat-rail-copied = Copied to clipboard
chat-rail-copied-text = Copied: { $text }
chat-rail-merge-clean = ✓ Clean
chat-rail-merge-conflicts = ✕ Conflicts
chat-rail-merge-blocked = Blocked
chat-rail-merge-behind = Behind
# The rail section for a chat on the repository's default branch: $branch is
# its name, such as main.
chat-rail-main-ci = CI on { $branch }
chat-rail-main-ci-none = No checks
chat-rail-main-ci-failed = { $count } failed
chat-rail-main-ci-running = { $count } running
chat-rail-main-ci-passed = { $passed }/{ $total } passed
# The same section's name in the rail's Sections menu.
chat-rail-main-ci-section = CI on default branch
# The verdict alone, when the listed checks do not account for it (more
# checks than were read, or required ones not reported yet).
chat-rail-main-ci-partial = { $verdict ->
    [failed] Failed
    [running] Running
   *[passed] Passed
}

# What was sent in this chat: pictures, files, pages, and links.
chat-rail-shared = Shared here
