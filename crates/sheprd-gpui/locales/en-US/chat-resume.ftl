# The composer's /resume: a picker of the earlier agent sessions of the
# chat's project (its Git repository and worktrees), which continues the
# one picked as a new chat.
chat-resume-command = Continue an earlier session of this project
chat-resume-search = Search messages, titles or branches
chat-resume-loading = Looking for this project's sessions…
chat-resume-empty = No earlier sessions of this project
chat-resume-no-match = No sessions match
# $error is why the index of agent sessions could not be read.
chat-resume-failed = Sessions could not be read: { $error }
# A session the agent gave no title.
chat-resume-untitled = Untitled session
# Beside a session a chat already shows: picking it goes to that chat.
chat-resume-open = Open
# $count is how many messages the session holds.
chat-resume-messages = { $count ->
    [one] { $count } message
   *[other] { $count } messages
}
# The palette's "Resume a Chat in This Project…" with no chat focused.
chat-resume-needs-chat = Focus a chat to resume an earlier session of its project
# The same command where this window cannot start a chat, such as with chats
# turned off or on a host whose sessions this computer does not index.
chat-resume-unavailable = Chats cannot be started here, so no session can be resumed

chat-resume-history-search = Search messages, titles, folders or branches
chat-resume-history-scope = Saved sessions on this computer across all projects
chat-resume-history-loading = Searching saved chats…
chat-resume-history-empty = No saved chats on this computer yet
chat-resume-history-resume = Resume
chat-resume-history-more = Showing the first { $count } results. Refine your search to find older chats.
chat-resume-history-local = Select a local workspace to resume a chat on this computer.
chat-resume-closed = Chat closed
chat-resume-undo-workspace = Return to the original workspace and use Reopen Closed Tab.
chat-resume-undo-gone = This chat is no longer available to undo. Try Chat History.
chat-resume-recent = Recently Closed Chats
chat-resume-all = All chats
chat-resume-recent-empty = No recently closed chats on this computer
chat-resume-recent-scope = Chats closed on this computer, most recently closed first
