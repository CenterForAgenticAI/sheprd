-- An agent row with the Mobile Agent View's right-click menu, laid out as the
-- worktree's: three large tiles (Settle, or Active for a settled one, Spaces,
-- Open) over rows for Favorites and Agent Actions. Each pick goes to the
-- drawing mod as `{ menu_pick = id }`.

type Props = {
	open: boolean?,
	settled: boolean?,
	favorite: boolean?,
	-- Sent on a right-click, to open this menu.
	context: any,
	theme: any,
	[number]: any,
}

local WIDTH = 280
-- Three across the card, inside its border and padding, 6 apart.
local TILE = 84

local ACTIVE_TILE = { id = "settle", label = "Settle", icon = "check" }
local SETTLED_TILE = { id = "wake", label = "Activate", icon = "arrow-up" }

local function tile(entry, theme)
	return ui.column {
		class = "mf-agent-tile",
		width = TILE, height = 72, shrink = false,
		align = "center", justify = "center",
		cursor = "pointer",
		msg = { menu_pick = entry.id },
		style = { gap = 8, radius = 10 },
		ui.icon { entry.icon, size = 22, style = { color = theme.accent } },
		ui.text { entry.label, size = 14 },
	}
end

local function item(id: string, label: string, icon: string)
	return ui.row {
		class = "mf-agent-item",
		height = 40, shrink = false,
		align = "center",
		cursor = "pointer",
		msg = { menu_pick = id },
		style = { gap = 12, padding = { x = 12, y = 0 }, radius = 8 },
		ui.icon { icon, size = 18, tone = "muted" },
		ui.text { label, size = 16, truncate = true },
	}
end

local function card_context_menu(open: boolean, settled: boolean, favorite: boolean, theme, ctx, child)
	-- Fast path: skip building the popover and menu items until right-clicked
	-- so scrolling never allocates hundreds of closed menu nodes.
	if not open then
		return ui.column { grow = true, gap = "none", context = ctx, child }
	end
	return ui.popover {
		class = "mf-agent-menu",
		open = true,
		dismiss = { close_menu = true },
		side = "bottom",
		align = "end",
		gap = 4,
		width = WIDTH,
		keys = { escape = { close_menu = true } },
		content = ui.column {
			gap = "none",
			width = WIDTH,
			style = { padding = { x = 6, y = 6 }, radius = 14, background = theme.background, border = "all", border_color = theme.active },
			ui.row {
				shrink = false,
				style = { gap = 6 },
				tile(if settled then SETTLED_TILE else ACTIVE_TILE, theme),
				tile({ id = "reveal", label = "Spaces", icon = "folder" }, theme),
				tile({ id = "open", label = "Open", icon = "external-link" }, theme),
			},
			ui.row { height = 1, shrink = false, style = { background = theme.active, margin = { x = 8, y = 5 } } },
			item("favorite", if favorite then "Remove from Favorites" else "Add to Favorites", if favorite then "star-off" else "star"),
			item("pane_menu", "Agent Actions…", "ellipsis"),
		},
		ui.column { grow = true, gap = "none", context = ctx, child },
	}
end

return component {
	title = "Sheprd Agent Menu",
	category = "Sheprd",
	icon = "ellipsis",
	description = "Wraps an agent row with its right-click menu: Settle or Activate, Spaces and Open tiles, then Favorites and Agent Actions.",
	when = "Around each agent row of the Mobile Agent View and the 3-Pane agent list.",
	props = {
		["open"] = "whether the menu shows",
		["settled"] = "whether the agent is settled, which offers Activate",
		["favorite"] = "whether the agent is a favorite, which offers to remove it",
		["context"] = "the message a right-click sends",
		["theme"] = "`app.sheprd_theme`",
	},
	example = { open = false, theme = {}, ui.text { "Fix failing tests" } },

	build = function(props: Props)
		return card_context_menu(props.open == true, props.settled == true, props.favorite == true, props.theme or {}, props.context, props[1])
	end,
}
