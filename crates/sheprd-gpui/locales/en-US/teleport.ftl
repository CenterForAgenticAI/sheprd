# Teleport: moving a worktree, its tabs, and its agents to another host.
# Host, repository, branch, tab, and program names are data, as are
# commands the destination runs.

teleport-title = Teleport
# Under the title: $worktree is the worktree moved, $host where it is now.
teleport-subtitle = { $project } · { $worktree } from { $host }
teleport-no-hosts = No other host is saved. Add one from Devices, then try again.
teleport-host-connected = Connected
teleport-host-ssh = Not connected; reached over SSH
# $host is the destination being checked.
teleport-checking = Checking { $host } and the running programs...
# The review's first line: where the work goes and how. $host is the
# destination, $repository the repository open there, $path a checkout.
teleport-to-origin = To { $host } · { $repository }. Same origin remote.
teleport-to-remote = To { $host } · { $repository }. Shares a remote.
teleport-to-name = To { $host } · { $repository }. Same name only; remotes differ.
teleport-to-reclaim = To { $host } · { $repository }. Brings the work back to the checkout it left.
teleport-to-existing = To { $host } · { $path }. Opens the checkout already there.
teleport-to-clone = To { $host } · { $path }. Clones the repository there first.
teleport-to-copy = To { $host } · { $path }. Copies the repository there first.
teleport-state = Branch { $branch } · { $unpushed ->
    [one] { $unpushed } unpushed commit
   *[other] { $unpushed } unpushed commits
} · { $changed ->
    [one] { $changed } changed file
   *[other] { $changed } changed files
}, { $untracked } untracked
teleport-github-token = { $host } cannot reach GitHub by itself, so your GitHub CLI token is installed for this repository there, for git pull and push.
teleport-github-unavailable = { $host } cannot reach GitHub, and the GitHub CLI here is not signed in, so pull and push will not work there.
teleport-name-only = Matched by name only: this repository's remotes differ there.
# A tab of the move, numbered from 1, with the label the user gave it.
teleport-tab = Tab { $number }
teleport-tab-labeled = Tab { $number }: { $label }
# A tab that runs in the destination's Herdr 2; $tab is its title above.
teleport-tab-herdr-2 = { $tab } · Herdr 2
# $tab is the tab's title; the tab will run in tmux on the destination.
teleport-tab-tmux = { $tab } · tmux
teleport-too-many-tabs = Too many tabs are open across your hosts to add { $count ->
    [one] the Herdr 2 tab
   *[other] { $count } Herdr 2 tabs
} this move opens. Close some first.
# $host, where the move starts or ends, is the one with too many tabs.
teleport-too-many-tabs-host = Too many tabs are open on { $host } to add { $count ->
    [one] the Herdr 2 tab
   *[other] { $count } Herdr 2 tabs
} this move opens there. Close some there first.
# What a pane runs on the destination. $program is a program's name,
# $agent the agent that continues, $command the command line,
# $chat one of the two chat lines, $arguments its agent's own arguments,
# $tools the names of MCP servers given to that chat alone.
teleport-pane-shell = Shell
teleport-pane-resume = { $program }: resume session
teleport-pane-resume-chat = { $agent } chat: continue with its history
teleport-pane-new-chat = { $agent } chat: start a new one, its history stays here
teleport-pane-chat-arguments = { $chat } ({ $arguments })
teleport-pane-chat-tools = { $chat }, without its extra tools: { $tools }
teleport-pane-handoff-again = { $program }: handoff note, then start again
teleport-pane-handoff-to = { $program }: handoff note, continued by { $agent }
teleport-pane-start = Start { $command }
teleport-pane-run = Run { $command }
teleport-pane-missing = { $program }: not installed there, skipped
teleport-left-behind = Unselected ignored files stay here. Once the destination is ready, programs here stop and the checkout stays.
teleport-moving-to = Moving to { $host }...
# The move's steps, as the progress line names them.
teleport-step-starting = Starting
teleport-step-discover = finding matching repositories
teleport-step-review = reviewing the move
teleport-step-clone = copying the repository to the destination
teleport-step-open = opening the repository on the destination
teleport-step-handoff = asking agents for handoff notes
teleport-step-capture = capturing commits and changes
teleport-step-transfer = copying changes to the destination
teleport-step-fetch = fetching the branch on the destination
teleport-step-create-worktree = creating the destination worktree
teleport-step-restore = restoring uncommitted changes
teleport-step-tabs = recreating tabs
teleport-step-retire = stopping programs in the source workspace
teleport-step-credentials = installing GitHub credentials on the destination
teleport-step-sessions = moving agent sessions
teleport-step-launch = starting programs
teleport-keeps-moving = Closing this dialog does not stop the move.
teleport-source-closes-later = The source workspace closes only once the destination is ready.
teleport-review = Review
teleport-moving = Moving...
teleport-close = Close
teleport-hide = Hide
teleport-cancel = Cancel
# What did not carry over in a move that otherwise finished, shown after
# it as $first. $program is a program name, $pane a pane's ID,
# $host the destination, and $error why.
teleport-warning-started-afresh = { $program } started afresh: { $error }
teleport-warning-envrc = The repository tracks .envrc, so GH_TOKEN was not added; git pull and push still work
teleport-warning-github = GitHub access was not set up: { $error }
teleport-warning-ignored-files = Ignored files were not copied: { $error }
teleport-warning-no-note-from = No handoff note from { $pane }: { $error }
teleport-warning-no-note = No handoff note: { $error }
teleport-warning-missing = { $program } is not installed on { $host }
teleport-warning-pane-open = The source pane stayed open: { $error }
# Flashes when the move ends with the dialog closed.
teleport-failed = Teleport failed: { $error }
teleport-done = Teleported to { $host }
# $first is the first warning, from the move itself.
teleport-done-warnings = { $count ->
    [one] Teleported to { $host } with one warning: { $first }
   *[other] Teleported to { $host } with { $count } warnings: { $first }
}

teleport-add-project = Add project and teleport
teleport-files-choose = Choose ignored files to copy…
teleport-files-retry = Retry ignored file scan
teleport-files-scanning = Checking for ignored files…
teleport-files-failed = Could not list ignored files. Both hosts need Python 3. You can still teleport without these files. { $error }
teleport-files-empty = No eligible ignored files. Whole ignored folders and files over 1 MiB are skipped.
teleport-files-summary = Copy ignored files · { $count } of { $total } selected · { $bytes } B
teleport-files-hint = Only select secrets you trust this host with. Existing files are never replaced. Ignored folders and files over 1 MiB are skipped.
teleport-files-bytes = { $bytes } B
teleport-files-truncated = Showing the first 64 eligible files.
teleport-files-limit = Select fewer files to stay within 8 MiB.
teleport-choose-project = Several projects match. Choose where to create the worktree.
teleport-change-host = Change host

# Why a worktree an agent asked to move by itself stays where it is. $host is
# a device's name.
teleport-stay-off = Automatic moves are off. The person can turn them on in Settings > General > Automatic moves.
teleport-stay-not-answered = { $host } has clearly more room, but the person has not answered yet whether worktrees may move there by themselves. The question stays on screen, and the answer counts for later moves.
teleport-stay-history = The record of earlier automatic moves cannot be read or saved, so nothing moves. The person can check that Sheprd’s state folder can be written to. If automatic-moves.json in it is damaged, quitting Sheprd and deleting that file starts a new record, but also clears the limits kept from the last 24 hours.
teleport-stay-unnamed = Sheprd cannot tell this worktree’s moves apart, because its repository, branch or a device has no name or one that is too long. So its limits cannot be kept, and it does not move by itself.
teleport-stay-cooldown = An automatic move of this worktree began a short time ago, whether or not it finished. Another one can begin in { $minutes ->
    [one] { $minutes } minute
   *[other] { $minutes } minutes
}.
teleport-stay-daily-limit = Automatic moves of this worktree already began { $moves ->
    [one] { $moves } time
   *[other] { $moves } times
} in the last 24 hours, counting those that did not finish.
teleport-stay-source-unknown = The load of this device is not known yet.
teleport-stay-source-not-busy = This device is not busy, so the worktree stays here.
teleport-stay-no-allowed-host = No other device that automatic moves may use can take this worktree now.
teleport-stay-target-unknown = The load of the allowed devices is not known yet.
teleport-stay-no-clear-gain = No allowed device has clearly more room than this one.
teleport-stay-would-return = { $host } has room, but an automatic move of this worktree to or from it began in the last 24 hours, whether or not it finished.
teleport-stay-host-taken = { $host } has room, but automatic moves of other worktrees there have just begun. Try again in a few minutes.

# An automatic move an agent asked for, in a notice card and in what the
# command and the agent's chat are told. $worktree is a branch, $host a
# device's name, $step what the move was doing, and $error why it failed.
teleport-auto-queued = { $worktree } will move by itself
teleport-auto-queued-detail = Waiting for its agents to finish. Quitting Sheprd drops the move.
teleport-auto-checking = Checking which device has room…
# Asked once for each device, with the buttons Cancel, Don’t allow and Allow.
teleport-auto-ask = Let { $worktree } move to { $host } by itself?
teleport-auto-ask-detail = An agent asked to move, and { $host } has clearly more room. If you allow it, Sheprd will not ask about { $host } again: any agent can move its worktree there. Small ignored files such as .env go along, passwords and keys included.
# Above the detail, once the move did not wait any longer.
teleport-auto-ask-late = The worktree stayed for now. Your answer counts for the next move.
teleport-auto-allow = Allow
teleport-auto-refuse = Don’t allow
# In what an agent reads about its waiting move.
teleport-auto-asking = Waiting for the person to answer whether worktrees may move to { $host } by themselves.
teleport-auto-moving = Moving { $worktree } to { $host }
teleport-auto-stopping = Stopping the move…
teleport-auto-moved = { $worktree } now runs on { $host }
teleport-auto-moved-detail = Build caches and ignored files stayed on { $host }.
# $count is how many small ignored files, such as .env, went along; $host is
# the device the worktree left.
teleport-auto-moved-files = { $count ->
    [one] { $count } small ignored file was copied too. Build caches and other ignored files stayed on { $host }.
   *[other] { $count } small ignored files were copied too. Build caches and other ignored files stayed on { $host }.
}
teleport-auto-untold = Its chat could not be told that it moved. Open it and ask the agent to go on.
teleport-auto-went-on = Work went on in the chat on { $host } during the move, so both copies are open. The agent on the new device was not asked to go on.
teleport-auto-unsure = Sheprd could not check whether work went on in the chat on { $host }, so both copies may be open. The agent on the new device was not asked to go on. Look at both, then go on in one of them.
teleport-auto-stayed = { $worktree } did not move
teleport-auto-dismiss = Dismiss
teleport-auto-show = Show
teleport-auto-busy = An automatic move is under way. Try again when it ends.
teleport-auto-not-allowed = Automatic moves to { $host } are not allowed. The person can allow them in Settings > General > Automatic moves.
teleport-auto-working = An agent in this worktree is still working. Add --when-idle to move once all of them are idle.
teleport-auto-expired = The worktree was not ready to move within 30 minutes, so the move was dropped.
teleport-auto-chat-gone = The chat that asked for the move is no longer open there.
teleport-auto-cancelled = The move was cancelled.
teleport-auto-abandoned = The command that asked for the move stopped waiting for the answer, so the worktree stays.
teleport-auto-quit = Sheprd quit before the move was done, so the worktree stays.
teleport-auto-failed = The move failed.
teleport-auto-failed-step = The move failed at this step: { $step }
teleport-auto-copy-left = { $error } A new worktree that nothing uses may remain on { $host }.
teleport-auto-would-move = { $host } has clearly more room, so the worktree would move there.
teleport-auto-would-move-idle = { $host } has clearly more room, so the worktree would move there once its agents are idle.
teleport-auto-would-ask = { $host } has clearly more room, so the worktree would move there once the person allows it. Sheprd asks them when the move is requested.
