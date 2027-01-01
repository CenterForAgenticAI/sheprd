# The chats a chat started: the strip above its message box, the Board tab
# in its right pane, and the Overview's cards.
chat-board-title = Board
# Headings over the chats in the Board tab, each followed by their number.
chat-board-needs-you = Needs you
chat-board-section-unknown = Status unknown
chat-board-section-working = Working
chat-board-section-planned = Planned
# $count is how many chats this chat started.
chat-board-started = { $count ->
    [one] { $count } chat started here
   *[other] { $count } chats started here
}
# Where one of them stands, beside its name.
chat-board-asks = asks you
chat-board-failed = stopped
chat-board-ready = ready
chat-board-not-ready = not ready
chat-board-working = working
chat-board-done = done
chat-board-merged = merged
# How many stand so, joined by dots.
chat-board-count-asks = { $count ->
    [one] { $count } asks you
   *[other] { $count } ask you
}
chat-board-count-sign-in = { $count } awaiting sign-in
chat-board-count-unknown = { $count } unknown
chat-board-count-failed = { $count } stopped
chat-board-count-ready = { $count } ready
chat-board-count-not-ready = { $count } not ready
chat-board-count-working = { $count } working
chat-board-count-merged = { $count } merged
chat-board-count-done = { $count } done
# What a check looks at, after its ✓ or ✕.
chat-board-check-build = build
chat-board-check-checks = checks
chat-board-check-lint = lint
chat-board-check-tests = tests
# Follows the checks: they ran after the agent last changed code.
chat-board-proof-after = after the last edit
chat-board-proof-none = no checks run
chat-board-proof-stale = edited since its last check
chat-board-thinking = thinking
chat-board-asks-in-chat = Asks something to answer in its chat
chat-board-merge = Merge…
# Asks a chat whose checks do not cover its code to run them, or fix them.
chat-board-send-back = Send back
chat-board-sending-back = Sending…
chat-board-open = Open chat
# $chat is the name of the chat that started this one.
chat-board-from = from { $chat }
