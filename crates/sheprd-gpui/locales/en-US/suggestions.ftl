# Suggestions: what the app proposes to do next outside any prompt.

suggestions-away-title = Ask an agent what needs you next
suggestions-away-reason = { $hours ->
    [one] You were away for an hour
   *[other] You were away for { $hours } hours
}
suggestions-away-prompt = Tell me what I need to do next, looking at all the pull requests I worked on in the past day and what is blocking them.
suggestions-usage-title = Look at your usage
suggestions-usage-reason = Today's tokens are { $times }× a usual day's
suggestions-start-agent = Start { $agent }
suggestions-start = Start agent
suggestions-open = Open { $panel }
suggestions-later = Later
suggestions-later-hint = Hide it for 4 hours
suggestions-dismiss = Dismiss
suggestions-dismiss-hint = Dismiss it; it is not suggested again today
suggestions-prompt-quote = “{ $prompt }”
suggestions-starting = Starting { $agent }…
suggestions-no-agent = No agent can start a chat on this device
suggestions-panel-no-bar = { $panel } shows in the activity bar; turn it on in Settings > Sidebar, or leave zen mode
suggestions-panel-hidden = { $panel } is turned off; turn it on in Settings > Sidebar
suggestions-welcome-title = Welcome back
suggestions-welcome-away = { $hours ->
    [one] You were away for an hour.
   *[other] You were away for { $hours } hours.
} { $count ->
    [one] One thing looks worth a look.
   *[other] { $count } things look worth a look.
}
suggestions-welcome-waiting = { $count ->
    [one] One suggestion is waiting.
   *[other] { $count } suggestions are waiting.
}
suggestions-welcome-more = { $count ->
    [one] One more waits in the status bar.
   *[other] { $count } more wait in the status bar.
}
suggestions-welcome-kept = Closing keeps them in the status bar.
suggestions-welcome-kept-hidden = Closing keeps them for the next time you come back.
suggestions-not-now = Not now
suggestions-chip = { $count ->
    [one] One suggestion
   *[other] { $count } suggestions
}
suggestions-list-title = Suggestions
