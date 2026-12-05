# A new worktree Herdr is still creating, shown in the sidebar under the
# workspace it was asked from until its own row appears.

# The row's name when the dialog named no branch or workspace.
worktree-creations-new-worktree = New worktree
# What the creation is doing, short enough for the sidebar. Git checks out
# every file before Herdr answers.
worktree-creations-creating = Git is checking out files
# Git refused a branch already checked out elsewhere, so that checkout is
# brought up to date and opened instead.
worktree-creations-reusing = Opening its existing checkout
worktree-creations-ready = Opening
# $error says why, in the daemon's or Git's words.
worktree-creations-failed = Not created: { $error }
# How long the creation has run, in whole seconds.
worktree-creations-elapsed = { $seconds }s
worktree-creations-retry = Retry
worktree-creations-dismiss = Dismiss
# What a screen reader says for the row. $name is the branch or workspace
# name, $state one of the lines above.
worktree-creations-label = { $name }: { $state }
# The connection or daemon restarted before Herdr answered.
worktree-creations-connection-lost = The connection restarted before Herdr answered. The worktree may still appear.
