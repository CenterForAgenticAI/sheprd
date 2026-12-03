# The menu a right-click on spaces picked with Cmd or Shift in the sidebar opens.
# Its heading; $count is how many spaces are picked.
space-automations-header = { $count ->
    [one] 1 space selected
   *[other] { $count } spaces selected
}
# $count picked spaces are kept for herdr-core or closed, so no automation runs there.
space-automations-skipped = { $count ->
    [one] 1 of them has no Herdr workspace to open a tab in and is left out
   *[other] { $count } of them have no Herdr workspace to open a tab in and are left out
}
# A row that runs the automation $name once per picked space.
space-automations-run = Run { $name }
space-automations-none = No approved automation runs per space here. Write one with for_each = "space".
space-automations-unread = This device's automations have not been read yet.
space-automations-clear = Clear selection
# The flash after a run starts; $name is the automation, $count the spaces.
space-automations-starting = { $count ->
    [one] Starting { $name } on 1 space
   *[other] Starting { $name } on { $count } spaces
}
