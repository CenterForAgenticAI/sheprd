# Mods that could not run or be listed. $name is a mod's name, as its
# mod.toml gives it; `[mods] disabled` is a config table and key.

error-mods-busy = Mod { $name } has too many messages waiting; try again
error-mods-disabled-name = `[mods] disabled` has an invalid name `{ $name }`
error-mods-not-running = No mod named { $name } is running
error-mods-spawn = Could not start a thread for mod { $name }
# $limit is the most mods the list may name.
error-mods-too-many-disabled = `[mods] disabled` lists more than { $limit } mods
# A mod's button or `update` ran a pane command while a Sheprd workspace
# (Herdr 2 or tmux) is in front with none of its panes to act on.
error-mods-command-unavailable = This mod's command needs a terminal pane, and this workspace shows none
