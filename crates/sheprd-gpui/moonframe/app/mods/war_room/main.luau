-- War Room Grid (Concept 02 · Full-Canvas Live Multi-Worktree Mosaic)
-- Owns the full window by default in a bold 3-column bento across your entire fleet.
-- Clicking any card focuses that agent and slides open the resizable Agent Pane.

local SHEPRD = "provider:sheprd"

local function harness_name(a)
	local raw = a.name or a.kind or "agent"
	if (raw == "herdr-acp" or raw == "sheprd-acp" or raw == "acp") and a.pane_name and a.pane_name ~= "" then
		local base = string.match(a.pane_name, "^([a-zA-Z]+)") or a.pane_name
		return string.upper(string.sub(base, 1, 1)) .. string.sub(base, 2)
	end
	return raw
end

local function fmt_diff(val, prefix: string): string
	local s = tostring(val)
	if string.sub(s, 1, 1) == prefix then return s end
	return prefix .. s
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			filter = previous and previous.filter or "all",
			cols = previous and previous.cols or 3,
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.filter then
			state.filter = msg.filter
		elseif msg.cols then
			state.cols = msg.cols
		elseif msg.open_agent then
			return state, {
				{ to = SHEPRD, msg = { focus_pane = msg.open_agent.pane, endpoint = msg.open_agent.endpoint } },
				{ to = "shell", msg = { show_overview_body = true } },
			}
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { agents = {}, workspaces = {} }
		local theme = app.sheprd_theme or {}
		local ws_by = {}
		for _, dev in sheprd.devices or {} do
			for _, ws in dev.workspaces or {} do
				ws_by[`{ws.endpoint or dev.id or "local"}/{ws.id}`] = ws
			end
		end
		for _, ws in sheprd.workspaces or {} do
			ws_by[`{ws.endpoint or "local"}/{ws.id}`] = ws
		end

		local counts = { all = 0, active = 0, blocked = 0, working = 0 }
		local tiles = {}
		for _, a in sheprd.agents or {} do
			counts.all += 1
			local is_blocked = a.status == "blocked"
			local is_working = a.status == "working"
			local is_active = is_blocked or is_working or a.unread or a.status == "done"
			if is_blocked then counts.blocked += 1 end
			if is_working then counts.working += 1 end
			if is_active then counts.active += 1 end

			local keep = state.filter == "all"
				or (state.filter == "active" and is_active)
				or (state.filter == "working" and is_working)
				or (state.filter == "blocked" and is_blocked)
			if keep then
				local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
				local st_col = (theme.status and theme.status[a.status]) or theme.muted
				local border = if a.focused then theme.accent elseif is_blocked then (theme.danger or "#dc3545") else theme.active
				table.insert(tiles, ui.column {
					grow = true,
					gap = "small",
					cursor = "pointer",
					msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
					style = {
						background = if a.focused then theme.active else theme.surface,
						radius = 12,
						border = "all",
						border_color = border,
						padding = { x = 12, y = 10 },
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.row { width = 8, height = 8, shrink = false, style = { radius = 4, background = st_col } },
						ui.row { grow = true, ui.text { a.title or a.workspace_label or a.name or "Agent", weight = "bold", truncate = true } },
						if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.text { (ws and ws.repo) or "Workspace", size = "small", weight = "semibold", tone = "muted", truncate = true },
						ui.text { "·", size = "small", tone = "muted" },
						ui.text { a.state or a.status or "idle", size = "small", weight = "semibold", style = { color = st_col }, truncate = true },
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.text { (ws and ws.branch) or a.workspace_label or "", size = "small", tone = "muted", truncate = true },
						ui.spacer(),
						if ws and ws.added then ui.text { fmt_diff(ws.added, "+"), size = "small", style = { color = theme.added or theme.success } } else false,
						if ws and ws.removed then ui.text { fmt_diff(ws.removed, "-"), size = "small", style = { color = theme.removed or theme.danger } } else false,
						ui.badge { harness_name(a) },
					},
				})
			end
		end

		local cols = state.cols or 3
		local rows = {}
		local i = 1
		while i <= #tiles do
			local row_items = {}
			for c = 0, cols - 1 do
				table.insert(row_items, tiles[i + c] or ui.row { grow = true })
			end
			table.insert(rows, ui.row { gap = "normal", shrink = false, table.unpack(row_items) })
			i += cols
		end

		local function fbtn(id, lbl)
			local on = state.filter == id
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { filter = id },
				style = { padding = { x = 9, y = 4 }, radius = 7, background = if on then theme.accent else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { lbl, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
			}
		end

		local function cbtn(n)
			local on = cols == n
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { cols = n },
				style = { padding = { x = 7, y = 4 }, radius = 6, background = if on then theme.active else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { `{n} col`, size = "small", weight = if on then "bold" else nil },
			}
		end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "normal",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				ui.text { "WAR ROOM", weight = "bold" },
				ui.badge { `{counts.all} agents` },
				if counts.working > 0 then ui.badge { `{counts.working} working` } else false,
				if counts.blocked > 0 then ui.badge { `{counts.blocked} blocked` } else false,
				ui.spacer(),
			},
			ui.row {
				align = "center",
				gap = "small",
				scroll = "x",
				shrink = false,
				fbtn("all", "All"),
				fbtn("active", `Active ({counts.active})`),
				fbtn("working", `Working ({counts.working})`),
				fbtn("blocked", `Blocked ({counts.blocked})`),
				ui.row { width = 1, height = 16, shrink = false, style = { background = theme.active, margin = { x = 2 } } },
				cbtn(1),
				cbtn(2),
				cbtn(3),
				cbtn(4),
			},
			ui.column { grow = true, scroll = true, gap = "normal", style = { padding = { bottom = 8 } }, table.unpack(rows) },
		}
	end,
}
