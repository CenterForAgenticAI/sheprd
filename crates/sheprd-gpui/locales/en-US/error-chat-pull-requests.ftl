# `sheprd chat pr`: an agent reading or adding to its chat's pull requests.

error-chat-pull-requests-closed = The chat ended the connection before it answered
error-chat-pull-requests-connect = The chat is not running or cannot be reached
# $reason is what the GitHub CLI said, in English.
error-chat-pull-requests-github = GitHub did not answer: { $reason }
error-chat-pull-requests-github-answer = GitHub's answer could not be read
# $variable is the environment variable's name.
error-chat-pull-requests-invalid-endpoint = { $variable } does not name a chat
error-chat-pull-requests-invalid-url = Not a GitHub pull request address, such as https://github.com/OWNER/REPO/pull/7
error-chat-pull-requests-io = Talking to the chat failed
# $pane is a pane's id.
error-chat-pull-requests-many-pane-chats = More than one chat runs in a pane named { $pane }: name it by its endpoint id
error-chat-pull-requests-no-chat = { $variable } is not set: run this as the agent of a Sheprd chat
error-chat-pull-requests-no-endpoint-dir = Neither XDG_STATE_HOME nor HOME is set, so the chat cannot be found
# $pane is a pane's id.
error-chat-pull-requests-no-pane-chat = No running chat was found in pane { $pane } on this computer
error-chat-pull-requests-no-pull-request = GitHub does not show that pull request to this account
# --pane and --cwd are command-line flags; do not translate them.
error-chat-pull-requests-no-rail-target = Not run by a Sheprd chat's agent: name a chat with --pane ID, or a worktree with --cwd PATH
error-chat-pull-requests-no-review-finding = No review finding { $report }:{ $finding } exists for this worktree
error-chat-pull-requests-no-review-report = No review report { $report } exists for this worktree
# $path is a file or folder, $reason the system's error.
error-chat-pull-requests-open = Could not open { $path }: { $reason }
# $reason says which part of the panel is wrong, in English.
error-chat-pull-requests-panel = The panel is not valid: { $reason }
# $reason is the JSON error, with its line and column, in English.
error-chat-pull-requests-panel-json = The panel JSON is not valid: { $reason }
error-chat-pull-requests-review = The review report is not valid: { $reason }
error-chat-pull-requests-review-json = The review JSON is not valid: { $reason }
error-chat-pull-requests-protocol = The chat sent a message this version cannot read
error-chat-pull-requests-refused = The chat refused the connection
# $reason is the chat's own reason, already in the reader's language.
error-chat-pull-requests-rejected = The chat refused: { $reason }
error-chat-pull-requests-timeout = The chat did not answer in time
