# Alerts asked for by hand on an agent or a workspace. Unlike a notification,
# one stays on screen until it is opened or dismissed.

# Menu rows on an agent, a tab, or a workspace.
finish-alerts-add = Alert Me When Finished
finish-alerts-cancel = Cancel Finish Alert

# Shown after asking for an alert. $name is the agent's or workspace's name.
finish-alerts-armed = You will be alerted when { $name } finishes
# The same, for one that is not working now.
finish-alerts-armed-idle = { $name } is not working. You will be alerted when its next turn finishes.
finish-alerts-cancelled = Finish alert cancelled
finish-alerts-gone = That agent is no longer running
# Shown when as many alerts wait as the app keeps.
finish-alerts-full = Too many alerts are waiting. Cancel one first.
# Shown when a finished alert is opened while its device or Herdr session is not connected.
finish-alerts-away = Connect to its device and session first

# The card's title. $count is how many it lists.
finish-alerts-heading = { $count ->
    [one] Finished
   *[other] { $count } finished
}
finish-alerts-open = Open
finish-alerts-dismiss = Dismiss
finish-alerts-dismiss-all = Dismiss All
