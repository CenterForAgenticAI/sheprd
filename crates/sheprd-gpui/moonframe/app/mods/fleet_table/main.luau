-- Fleet Table (Concept 17 · Full-Canvas Linear High-Density Ops Grid)
-- Owns the full window by default; clicking any row opens the resizable Agent Drawer.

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

local function is_random_slug(s: string?): boolean
	if type(s) ~= "string" or s == "" then return false end
	local cleaned = string.gsub(string.lower(s), "^worktree[/%-]", "")
	return string.match(cleaned, "^[a-z]+%-[a-z]+%-[0-9a-f][0-9a-f][0-9a-f][0-9a-f]$") ~= nil
end

local function smart_agent_title(a, ws): string
	if a.title and a.title ~= "" and not is_random_slug(a.title) and (not ws or a.title ~= ws.repo) then
		return a.title
	end
	if ws and ws.origin and ws.origin.title and ws.origin.title ~= "" then return ws.origin.title end
	if ws and ws.note and ws.note ~= "" then return ws.note end
	if ws and ws.label and ws.label ~= "" and not is_random_slug(ws.label) and ws.label ~= ws.repo then return ws.label end
	if ws and ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) and ws.branch ~= "main" and ws.branch ~= "master" then
		return ws.branch
	end
	local h = harness_name(a)
	local repo = (ws and ws.repo) or nil
	return if repo then `{h} · {repo}` else h
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			query = "",
			status = "all",
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.query ~= nil then
			state.query = msg.value or ""
		elseif msg.clear then
			state.query = ""
		elseif msg.status then
			state.status = msg.status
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
		local q = string.lower(state.query or "")
		local ws_by = {}
		for _, dev in sheprd.devices or {} do
			for _, ws in dev.workspaces or {} do
				ws_by[`{ws.endpoint or dev.id or "local"}/{ws.id}`] = ws
			end
		end
		for _, ws in sheprd.workspaces or {} do
			ws_by[`{ws.endpoint or "local"}/{ws.id}`] = ws
		end

		local rows = {}
		for _, a in sheprd.agents or {} do
			local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
			local proj = (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "—"
			local title = smart_agent_title(a, ws)
			local raw_branch = (ws and ws.branch) or ""
			local random_branch = is_random_slug(raw_branch)
			local branch_display = if raw_branch == "" then "—" elseif random_branch then "worktree" else raw_branch
			local base_host = (ws and ws.host) or a.host or "Local"
			local backend_tag = if (ws and ws.show_backend) or a.show_backend then (ws and ws.backend_label) or a.backend_label else nil
			local host = if backend_tag then `{base_host} · {backend_tag}` else base_host
			local st = a.status or "idle"
			local hay = string.lower(`{proj} {title} {raw_branch} {a.name or ""} {host} {st} {(ws and ws.pr) or ""}`)
			local ok_q = q == "" or string.find(hay, q, 1, true) ~= nil
			local ok_s = state.status == "all" or st == state.status

			if ok_q and ok_s then
				local st_col = (theme.status and theme.status[st]) or theme.muted
				table.insert(rows, ui.row {
					align = "center",
					gap = "small",
					shrink = false,
					cursor = "pointer",
					msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
					style = {
						padding = { x = 12, y = 7 },
						background = if a.focused then theme.active else nil,
						border = "bottom",
						border_color = theme.active,
					},
					ui.row { width = 92, shrink = false, align = "center", gap = "small",
						ui.row { width = 7, height = 7, shrink = false, style = { radius = 4, background = st_col } },
						ui.text { st, size = "small", weight = "semibold", style = { color = st_col } },
					},
					ui.row { width = 124, shrink = false, ui.text { proj, size = "small", weight = "semibold", truncate = true } },
					ui.row {
						grow = true,
						align = "center",
						gap = "small",
						if a.unread then ui.row { width = 6, height = 6, shrink = false, style = { radius = 3, background = theme.unread or theme.accent } } else false,
						ui.row { grow = true, ui.text { title, size = "small", weight = if a.unread or a.focused then "bold" else nil, truncate = true } },
						if a.drafted then ui.text { "Draft", size = "small", weight = "semibold", style = { color = theme.accent } } else false,
					},
					ui.row {
						width = 180,
						shrink = false,
						ui.text { branch_display, size = "small", tone = "muted", truncate = true, style = if random_branch then { opacity = 0.45 } else nil },
					},
					ui.row { width = 100, shrink = false, ui.text { harness_name(a), size = "small", tone = "muted", truncate = true } },
					ui.row { width = 80, shrink = false, ui.text { host, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 120, shrink = false, gap = "small", align = "center",
						if ws and ws.added then ui.text { fmt_diff(ws.added, "+"), size = "small", style = { color = theme.added or theme.success } } elseif ws and ws.dirty then ui.text { "● dirty", size = "small", style = { color = theme.warning } } else ui.text { "—", size = "small", tone = "muted" },
						if ws and ws.removed then ui.text { fmt_diff(ws.removed, "-"), size = "small", style = { color = theme.removed or theme.danger } } else false,
						if ws and type(ws.ahead) == "number" and ws.ahead > 0 then ui.text { `↑{ws.ahead}`, size = "small", tone = "muted" } else false,
					},
					ui.row { width = 72, shrink = false, justify = "end",
						if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else ui.text { "—", size = "small", tone = "muted" },
					},
				})
			end
		end

		local function pill(id, lbl)
			local on = state.status == id
			return ui.row {
				shrink = false,
				cursor = "pointer",
				msg = { status = id },
				style = { padding = { x = 9, y = 4 }, radius = 7, background = if on then theme.accent else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { lbl, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
			}
		end

		return ui.column {
			grow = true,
			gap = "none",
			style = { background = theme.background },
			ui.row {
				align = "center",
				gap = "small",
				scroll = "x",
				shrink = false,
				style = { padding = { x = 12, y = 8 }, border = "bottom", border_color = theme.active, background = theme.sidebar },
				ui.text { "FLEET TABLE", weight = "bold" },
				ui.row { width = 220, shrink = false, ui.input { id = "fleet-search", value = state.query, placeholder = "Filter agents, branches…", change = { query = true }, keys = { escape = { clear = true } } } },
				pill("all", "All"),
				pill("blocked", "Needs You"),
				pill("working", "Working"),
				pill("done", "Done"),
				ui.spacer(),
				ui.text { `{#rows} rows`, size = "small", tone = "muted" },
			},
			ui.row {
				align = "center",
				gap = "small",
				shrink = false,
				style = { padding = { x = 12, y = 5 }, border = "bottom", border_color = theme.active, background = theme.surface },
				ui.row { width = 92, shrink = false, ui.text { "STATUS", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 124, shrink = false, ui.text { "PROJECT", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { grow = true, ui.text { "AGENT / WORKTREE", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 180, shrink = false, ui.text { "BRANCH", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 100, shrink = false, ui.text { "HARNESS", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 80, shrink = false, ui.text { "HOST", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 120, shrink = false, ui.text { "DIFF", size = "small", tone = "muted", weight = "semibold" } },
				ui.row { width = 72, shrink = false, justify = "end", ui.text { "PR", size = "small", tone = "muted", weight = "semibold" } },
			},
			ui.column { grow = true, scroll = true, gap = "none", table.unpack(rows) },
		}
	end,
}
