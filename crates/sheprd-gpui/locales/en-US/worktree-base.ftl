# The new worktree dialog's Base dropdown, which chooses the commit the new
# branch starts from. Its first row is HEAD, the commit the checkout has
# checked out; "HEAD" is Git's name and is never translated.

# The first row when HEAD is on a branch. $branch is that branch's name.
worktree-base-head = HEAD ({ $branch })
# Under the disabled dropdown when the window cannot read the repository's
# branches. $base is what the new branch starts from instead, such as HEAD.
worktree-base-remote-herdr-1 = Branches cannot be listed for Herdr 1 on a remote host. The new branch starts from { $base }.
# Under the disabled dropdown when the typed branch name already exists,
# because Git then checks out that branch instead of making a new one.
worktree-base-branch-exists = { $branch } already exists, so it is checked out as it is. No base is used.
# A command asked for a base branch the repository does not have.
worktree-base-missing = No local branch is named { $branch }, so the new branch starts from HEAD.
