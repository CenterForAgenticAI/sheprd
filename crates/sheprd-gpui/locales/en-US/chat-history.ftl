# The header over the first row when older entries live in the chat's kept
# thread on disk, are loading, or were trimmed.
chat-history-load = Load earlier messages
# $count: the prompts sent before the first message loaded.
chat-history-load-count = { $count ->
    [one] Load earlier messages · { $count } earlier prompt
   *[other] Load earlier messages · { $count } earlier prompts
}
chat-history-loading = Loading earlier messages…
chat-history-loading-count = { $count ->
    [one] Loading earlier messages… { $count } prompt to go
   *[other] Loading earlier messages… { $count } prompts to go
}
chat-history-trimmed = Earlier messages were trimmed

# The timeline's marker after the first prompt, for those it leaves out.
# $count: how many prompts.
chat-history-hidden = { $count ->
    [one] { $count } prompt not shown
   *[other] { $count } prompts not shown
}
chat-history-hidden-some = Some prompts not shown
chat-history-hidden-deleted = The oldest were deleted: this conversation reached its size limit.
