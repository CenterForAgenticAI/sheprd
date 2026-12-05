-- Spaces & Peek (Concept 19 · Inspired by Arc Browser)
-- Top: 4 Pinned Essential super-tiles (Needs You, Working, Ready PRs, Hosts)
-- Middle: Space-scoped Pinned Worktrees + Today scratch list
-- Bottom: Space switcher tabs

local SHEPRD = "provider:sheprd"

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			space = previous and previous.space or "all",
			filter_tile = nil, -- "blocked" | "working" | "prs" | nil
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.space then
			state.space = msg.space
			state.filter_tile = nil
		elseif msg.tile then
			state.filter_tile = if state.filter_tile == msg.tile then nil else msg.tile
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { agents = {}, workspaces = {}, devices = {} }
		local theme = app.sheprd_theme or {}

		local blocked_n, working_n, pr_n = 0, 0, 0
		for _, a in sheprd.agents or {} do
			if a.status == "blocked" then blocked_n += 1
			elseif a.status == "working" then working_n += 1
			end
		end
		local spaces = { "all" }
		local seen = { all = true }
		for _, ws in sheprd.workspaces or {} do
			if ws.pr then pr_n += 1 end
			local repo = ws.repo
			if repo and not seen[repo] then
				seen[repo] = true
				table.insert(spaces, repo)
			end
		end

		local function essential_tile(id, label, count, tint)
			local on = state.filter_tile == id
			return ui.column {
				grow = true,
				gap = "none",
				cursor = "pointer",
				msg = { tile = id },
				style = {
					padding = { x = 9, y = 7 },
					radius = 11,
					border = "all",
					border_color = if on then theme.accent else theme.active,
					background = if on then theme.active else theme.surface,
				},
				ui.text { label, size = "small", weight = "bold", style = { color = tint or theme.subtext } },
				ui.text { tostring(count), size = "large", weight = "bold", style = { color = tint or theme.foreground } },
			}
		end

		local pinned_rows = {}
		local today_rows = {}
		for _, ws in sheprd.workspaces or {} do
			local ok_space = state.space == "all" or ws.repo == state.space
			local ok_tile = state.filter_tile == nil
				or (state.filter_tile == "blocked" and ws.agent_status == "blocked")
				or (state.filter_tile == "working" and ws.agent_status == "working")
				or (state.filter_tile == "prs" and ws.pr ~= nil)
			if ok_space and ok_tile then
				local st_col = (theme.status and theme.status[ws.agent_status]) or theme.muted
				local row = ui.row {
					align = "center",
					gap = "small",
					shrink = false,
					cursor = "pointer",
					msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
					to = SHEPRD,
					style = {
						padding = { x = 9, y = 6 },
						radius = 9,
						background = if ws.focused then theme.surface else nil,
						border = if ws.focused then "all" else nil,
						border_color = theme.accent,
					},
					ui.row { width = 7, height = 7, shrink = false, style = { radius = 4, background = st_col } },
					ui.row { grow = true, ui.text { ws.label, size = "small", weight = if ws.focused then "bold" else "semibold", truncate = true } },
					if ws.pr then ui.text { ws.pr, size = "small", style = { color = ws.pr_color or theme.success } } else false,
				}
				if ws.agent_status == "blocked" or ws.agent_status == "working" or ws.pr then
					table.insert(pinned_rows, row)
				else
					table.insert(today_rows, row)
				end
			end
		end

		local space_btns = {}
		for _, sp in ipairs(spaces) do
			local on = state.space == sp
			table.insert(space_btns, ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { space = sp },
				style = { padding = { x = 8, y = 3 }, radius = 999, background = if on then theme.accent else nil },
				ui.text { if sp == "all" then "All" else sp, size = "small", weight = "bold", style = { color = if on then theme.on_accent else theme.subtext } },
			})
		end

		local list_rows = {}
		if #pinned_rows > 0 then
			table.insert(list_rows, ui.text { `PINNED WORKTREES · {#pinned_rows}`, size = "small", weight = "bold", tone = "muted" })
			for _, r in ipairs(pinned_rows) do table.insert(list_rows, r) end
		end
		table.insert(list_rows, ui.row {
			shrink = false,
			style = { padding = { top = if #pinned_rows > 0 then 8 else 2 }, border = if #pinned_rows > 0 then "top" else nil, border_color = theme.active },
			ui.text { `TODAY · {#today_rows}`, size = "small", weight = "bold", tone = "muted" },
		})
		for _, r in ipairs(today_rows) do table.insert(list_rows, r) end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "small",
			style = { background = theme.sidebar, border = "right", border_color = theme.active },
			-- 4 Pinned Essentials (2x2 grid)
			ui.row { gap = "small", shrink = false,
				essential_tile("blocked", "NEEDS YOU", blocked_n, theme.danger),
				essential_tile("prs", "OPEN PRs", pr_n, theme.success),
			},
			ui.row { gap = "small", shrink = false,
				essential_tile("working", "WORKING", working_n, theme.warning),
				ui.column {
					grow = true, gap = "none", cursor = "pointer", msg = { devices_overview = true }, to = SHEPRD,
					style = { padding = { x = 9, y = 7 }, radius = 11, border = "all", border_color = theme.active, background = theme.surface },
					ui.text { "HOSTS", size = "small", weight = "bold", tone = "muted" },
					ui.text { tostring(#(sheprd.devices or {})), size = "large", weight = "bold" },
				},
			},
			-- Pinned + Today list
			ui.column {
				grow = true,
				scroll = true,
				gap = "small",
				style = { padding = { bottom = 8 } },
				table.unpack(list_rows),
			},
			-- Bottom Space Switcher
			ui.row {
				align = "center",
				scroll = "x",
				gap = "small",
				shrink = false,
				style = { padding = { top = 6 }, border = "top", border_color = theme.active },
				table.unpack(space_btns),
			},
		}
	end,
}
