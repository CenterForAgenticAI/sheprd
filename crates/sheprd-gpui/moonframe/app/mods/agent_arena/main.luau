-- Agent Arena (Concept 16 · Full-Canvas Best-of-N Parallel Comparison)
-- Full-window 4-column contender comparison arena; clicking a lane opens the Agent Pane.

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
		return { active = previous and previous.active or false }
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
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

		local cards = {}
		local count = 0
		for _, a in sheprd.agents or {} do
			if count < 12 then
				count += 1
				local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
				local st_col = (theme.status and theme.status[a.status]) or theme.muted
				table.insert(cards, ui.column {
					grow = true,
					gap = "small",
					cursor = "pointer",
					msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
					style = {
						background = if a.focused then theme.active else theme.surface,
						radius = 12,
						border = "all",
						border_color = if a.focused then theme.accent elseif a.status == "done" then (theme.success or "#0d9488") else theme.active,
						padding = { x = 14, y = 12 },
					},
					ui.row {
						align = "center",
						gap = "small",
						ui.badge { `Lane {count}` },
						ui.text { harness_name(a), weight = "bold", truncate = true },
						ui.spacer(),
						ui.text { a.state or a.status or "idle", size = "small", weight = "bold", style = { color = st_col } },
					},
					ui.text { a.title or a.workspace_label or "Worktree", weight = "semibold", truncate = true },
					ui.text { (ws and ws.repo) or "Workspace", size = "small", tone = "muted", truncate = true },
					ui.row {
						gap = "small",
						align = "center",
						ui.text { (ws and ws.branch) or a.workspace_label or "", size = "small", tone = "muted", truncate = true },
						ui.spacer(),
						if ws and ws.added then ui.text { fmt_diff(ws.added, "+"), size = "small", style = { color = theme.added or theme.success } } else false,
						if ws and ws.removed then ui.text { fmt_diff(ws.removed, "-"), size = "small", style = { color = theme.removed or theme.danger } } else false,
						if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "bold", style = { color = ws.pr_color or theme.success } } else false,
					},
				})
			end
		end

		local rows = {}
		local i = 1
		while i <= #cards do
			local cols = {}
			for c = 0, 3 do
				table.insert(cols, cards[i + c] or ui.row { grow = true })
			end
			table.insert(rows, ui.row { gap = "normal", shrink = false, table.unpack(cols) })
			i += 4
		end

		return ui.column {
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				ui.text { "AGENT ARENA · SIDE-BY-SIDE COMPARE", weight = "bold" },
				ui.badge { `{count} contenders` },
				ui.spacer(),
				ui.row {
					shrink = false,
					cursor = "pointer",
					msg = { command = "new_worktree" },
					to = SHEPRD,
					style = { padding = { x = 10, y = 5 }, radius = 8, background = theme.accent },
					ui.text { "+ Add Contender", size = "small", weight = "semibold", style = { color = theme.on_accent } },
				},
			},
			ui.column { grow = true, scroll = true, gap = "normal", table.unpack(rows) },
		}
	end,
}
