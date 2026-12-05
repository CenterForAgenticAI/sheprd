-- Settled Stream (Inspired by T3 Code & iOS Agent View)
-- Merges concepts 21 + 11 + 01 + 09:
--   • Search box + Horizontal Project Filter Chips (no nested project folders)
--   • Rich 3-line Active Agent Cards (Project + Status / Bold Title / Branch + Host + PR + Agent)
--   • One-click "Settle" to collapse Done/Read agents into a quiet 1-line Settled section
--   • Clicking or waking a Settled row promotes it right back to Active

local SHEPRD = "provider:sheprd"
local meta_row = use "sheprd-meta-row"

local function is_random_slug(s: string?): boolean
	if type(s) ~= "string" or s == "" then return false end
	local cleaned = string.gsub(string.lower(s), "^worktree[/%-]", "")
	return string.match(cleaned, "^[a-z]+%-[a-z]+%-[0-9a-f][0-9a-f][0-9a-f][0-9a-f]$") ~= nil
end

local function smart_agent_title(a, ws, harness: string): (string, boolean)
	if a.title and a.title ~= "" and not is_random_slug(a.title) and (not ws or a.title ~= ws.repo) then
		return a.title, false
	end
	if ws and ws.origin and ws.origin.title and ws.origin.title ~= "" then
		return ws.origin.title, false
	end
	if ws and ws.note and ws.note ~= "" then
		return ws.note, true
	end
	if ws and ws.label and ws.label ~= "" and not is_random_slug(ws.label) and ws.label ~= ws.repo then
		return ws.label, false
	end
	if ws and ws.branch and ws.branch ~= "" and not is_random_slug(ws.branch) and ws.branch ~= "main" and ws.branch ~= "master" then
		return ws.branch, false
	end
	local repo = (ws and ws.repo) or (if a.workspace_label and not is_random_slug(a.workspace_label) then a.workspace_label else nil)
	if repo and repo ~= "" then return `{harness} · {repo}`, false end
	return harness, false
end

local PRIORITY = { blocked = 0, done = 1, working = 2, idle = 3, unknown = 4 }

local function build_workspace_index(sheprd)
	local by_key = {}
	local projects = {}
	local seen_proj = {}
	local function add_ws(ws, dev)
		local key = `{ws.endpoint or (dev and dev.id) or "local"}/{ws.id}`
		if not by_key[key] then
			by_key[key] = { ws = ws, dev = dev }
		elseif dev and not by_key[key].dev then
			by_key[key].dev = dev
		end
		local pid = ws.project_id or ws.repo or ws.label
		local pname = ws.project_name or ws.repo or ws.label
		if pid and not seen_proj[pid] then
			seen_proj[pid] = true
			table.insert(projects, {
				id = pid,
				name = pname or pid,
				color = ws.repo_tile and ws.repo_tile.background or nil,
			})
		end
	end
	-- Index enriched `sheprd.workspaces` first so cross-host project_id / host / backend survive.
	for _, ws in sheprd.workspaces or {} do
		add_ws(ws, nil)
	end
	for _, dev in sheprd.devices or {} do
		for _, ws in dev.workspaces or {} do
			add_ws(ws, dev)
		end
	end
	return by_key, projects
end

local function harness_name(agent)
	local raw = agent.name or agent.kind or "agent"
	if (raw == "herdr-acp" or raw == "sheprd-acp" or raw == "acp") and agent.pane_name and agent.pane_name ~= "" then
		local base = string.match(agent.pane_name, "^([a-zA-Z]+)") or agent.pane_name
		return string.upper(string.sub(base, 1, 1)) .. string.sub(base, 2)
	end
	return raw
end

local function status_label(agent)
	local st = agent.status or "unknown"
	if st == "blocked" then return "● Needs you"
	elseif st == "done" then return "✓ Done"
	elseif st == "working" then return if agent.state and agent.state ~= "" then `◌ {agent.state}` else "◌ Working"
	elseif st == "idle" then return if agent.unread then "✓ Done" else "Ready"
	end
	return ""
end

local function status_color(status, theme, unread)
	local sc = theme.status or {}
	if status == "blocked" then return sc.blocked or theme.danger or "#dc3545"
	elseif status == "done" or (status == "idle" and unread) then return sc.done or theme.success or "#0d9488"
	elseif status == "working" then return sc.working or theme.warning or "#c98a00"
	end
	return theme.subtext or theme.muted
end

local function agent_key(agent)
	return `{agent.endpoint or "local"}/{agent.pane or agent.workspace or agent.name or "a"}`
end

return mod {
	init = function(previous)
		return {
			active = if previous and previous.active ~= nil then previous.active else true,
			project = previous and previous.project or "all",
			query = "",
			settled = previous and previous.settled or {},
			settled_folded = previous and previous.settled_folded or false,
			unread_only = previous and previous.unread_only or false,
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then
			state.active = msg.active == true
		elseif msg.project then
			state.project = msg.project
		elseif msg.query ~= nil then
			state.query = msg.value or ""
		elseif msg.clear_query then
			state.query = ""
		elseif msg.toggle_unread then
			state.unread_only = not state.unread_only
		elseif msg.toggle_settled_fold then
			state.settled_folded = not state.settled_folded
		elseif msg.settle then
			state.settled[msg.settle] = true
		elseif msg.wake then
			state.settled[msg.wake] = nil
		elseif msg.focus_and_wake then
			state.settled[msg.focus_and_wake.key] = nil
			return state, { { to = SHEPRD, msg = { focus_pane = msg.focus_and_wake.pane, endpoint = msg.focus_and_wake.endpoint } } }
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { agents = {}, workspaces = {}, devices = {} }
		local theme = app.sheprd_theme or {}
		local ws_index, projects = build_workspace_index(sheprd)
		local q = string.lower(state.query or "")

		-- Horizontal Project Filter Chips
		local chips = {
			ui.row {
				class = "mf-chip",
				shrink = false,
				cursor = "pointer",
				msg = { project = "all" },
				style = {
					padding = { x = 8, y = 3 },
					radius = 7,
					border = "all",
					border_color = if state.project == "all" then theme.accent else theme.active,
					background = if state.project == "all" then theme.accent else theme.surface,
				},
				ui.text { "All", size = "small", weight = "semibold", style = { color = if state.project == "all" then theme.on_accent else theme.foreground } },
			},
		}
		for i, proj in ipairs(projects) do
			if i <= 6 then
				local active = state.project == proj.id
				table.insert(chips, ui.row {
					class = "mf-chip",
					align = "center",
					gap = "small",
					shrink = false,
					cursor = "pointer",
					msg = { project = proj.id },
					style = {
						padding = { x = 7, y = 3 },
						radius = 7,
						border = "all",
						border_color = if active then theme.accent else theme.active,
						background = if active then theme.accent else theme.surface,
					},
					if proj.color then ui.row { width = 6, height = 6, shrink = false, style = { radius = 3, background = proj.color } } else false,
					ui.text { proj.name, size = "small", weight = "semibold", truncate = true, style = { color = if active then theme.on_accent else theme.foreground } },
				})
			end
		end

		-- Partition agents into Active (3-line cards) vs Settled (1-line quiet rows)
		local active_items = {}
		local settled_items = {}
		for _, agent in sheprd.agents or {} do
			local key = agent_key(agent)
			local ws_entry = ws_index[`{agent.endpoint or "local"}/{agent.workspace or ""}`]
			local ws = ws_entry and ws_entry.ws
			local harness = harness_name(agent)
			local proj_id = (ws and ws.project_id) or agent.project_id or (ws and ws.repo) or (if agent.workspace_label and not is_random_slug(agent.workspace_label) then agent.workspace_label else "Workspace")
			local proj = (ws and ws.project_name) or agent.project_name or (ws and ws.repo) or (if agent.workspace_label and not is_random_slug(agent.workspace_label) then agent.workspace_label else "Workspace")
			local title, used_note = smart_agent_title(agent, ws, harness)
			local branch = (ws and ws.branch) or agent.workspace_label or ""
			local host = (ws and ws.host) or agent.host or (ws_entry and ws_entry.dev and ws_entry.dev.label) or "Local"

			local matches_proj = state.project == "all" or proj_id == state.project or proj == state.project
			local hay = string.lower(`{proj} {title} {branch} {host} {agent.name or ""} {(ws and ws.pr) or ""} {(ws and ws.note) or ""}`)
			local matches_q = q == "" or string.find(hay, q, 1, true) ~= nil
			local matches_unread = (not state.unread_only) or agent.unread == true or agent.status == "blocked"

			if matches_proj and matches_q and matches_unread then
				local is_settled = state.settled[key] == true
				-- Blocked or working agents automatically rise back into Active
				if agent.status == "blocked" or agent.status == "working" then
					is_settled = false
				end
				local item = { agent = agent, key = key, ws = ws, proj = proj, title = title, used_note = used_note, branch = branch, host = host }
				if is_settled then
					table.insert(settled_items, item)
				else
					table.insert(active_items, item)
				end
			end
		end

		table.sort(active_items, function(a, b)
			local pa = PRIORITY[a.agent.status or "unknown"] or 4
			local pb = PRIORITY[b.agent.status or "unknown"] or 4
			if pa ~= pb then return pa < pb end
			if a.agent.unread ~= b.agent.unread then return a.agent.unread == true end
			return a.title < b.title
		end)

		local cards = {}
		for _, item in ipairs(active_items) do
			local a = item.agent
			local ws = item.ws
			local st = a.status or "unknown"
			local st_col = status_color(st, theme, a.unread)
			local is_blocked = st == "blocked"
			local border_col = if a.focused then theme.accent elseif is_blocked then (theme.danger or "#dc3545") else theme.active
			local bg_col = if a.focused then theme.active else theme.surface

			table.insert(cards, ui.column {
				class = "mf-agent-card",
				gap = "none",
				shrink = false,
				cursor = "pointer",
				msg = { focus_pane = a.pane, endpoint = a.endpoint },
				to = SHEPRD,
				context = { menu = "agent", pane = a.pane, endpoint = a.endpoint },
				style = {
					background = bg_col,
					radius = 10,
					border = "all",
					border_color = border_col,
					padding = { x = 9, y = 7 },
				},
				-- Line 1: Project + PR/Issue tag + Live Status + Settle action
				ui.row {
					align = "center",
					gap = "small",
					if ws and ws.repo_tile then ui.row { width = 7, height = 7, shrink = false, style = { radius = 2, background = ws.repo_tile.background } } else false,
					ui.text { item.proj, size = "small", tone = "muted", weight = "semibold", truncate = true },
					if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } elseif ws and ws.origin and ws.origin.identifier then ui.text { ws.origin.identifier, size = "small", weight = "semibold", style = { color = theme.accent } } else false,
					ui.spacer(),
					if st == "done" or st == "idle" then ui.row {
						class = "mf-settle-btn",
						cursor = "pointer",
						msg = { settle = item.key },
						tooltip = "Collapse into Settled",
						style = { padding = { x = 5, y = 1 }, radius = 5, border = "all", border_color = theme.active, background = theme.sidebar },
						ui.text { "Settle ✓", size = "small", tone = "muted" },
					} else false,
					ui.text { status_label(a), size = "small", weight = "semibold", style = { color = st_col } },
				},
				-- Line 2: Crisp Bold Agent / Task Title
				ui.row {
					align = "center",
					gap = "small",
					style = { padding = { top = 2, bottom = 3 } },
					if a.unread then ui.row { width = 6, height = 6, shrink = false, style = { radius = 3, background = theme.unread or theme.accent } } else false,
					ui.text { item.title, weight = "bold", truncate = true },
				},
				-- Line 3: Meaningful git/diff/branch/draft signals (random worktree slugs suppressed)
				meta_row {
					ws = ws,
					agent = a,
					multi = sheprd.multi == true,
					theme = theme,
					show_pr = false,
					skip_note = item.used_note,
				},
			})
		end

		if #cards == 0 then
			table.insert(cards, ui.row {
				padding = "normal",
				justify = "center",
				ui.text { "All clear — zero active agents match filter", size = "small", tone = "muted" },
			})
		end

		-- Iconic "Settled" 1-line quiet section
		table.insert(cards, ui.row {
			align = "center",
			gap = "small",
			cursor = "pointer",
			msg = { toggle_settled_fold = true },
			style = {
				padding = { top = 10, bottom = 4, x = 4 },
				margin = { top = 4 },
				border = "top",
				border_color = theme.active,
			},
			ui.text { "Settled", size = "small", weight = "semibold", tone = "muted" },
			ui.spacer(),
			ui.text { `{#settled_items} {if state.settled_folded then "▸" else "▾"}`, size = "small", tone = "muted" },
		})

		if not state.settled_folded then
			for _, item in ipairs(settled_items) do
				local a = item.agent
				local ws = item.ws
				table.insert(cards, ui.row {
					class = "mf-settled-row",
					align = "center",
					gap = "small",
					shrink = false,
					cursor = "pointer",
					msg = { focus_and_wake = { key = item.key, pane = a.pane, endpoint = a.endpoint } },
					context = { menu = "agent", pane = a.pane, endpoint = a.endpoint },
					style = {
						padding = { x = 8, y = 5 },
						radius = 7,
						background = if a.focused then theme.active else nil,
					},
					if ws and ws.repo_tile then ui.row { width = 6, height = 6, shrink = false, style = { radius = 2, background = ws.repo_tile.background } } else false,
					ui.row { grow = true, ui.text { item.title, size = "small", tone = if a.focused then nil else "muted", weight = if a.focused then "semibold" else nil, truncate = true } },
					ui.text { harness_name(a), size = "small", tone = "muted" },
				})
			end
		end

		return ui.column {
			class = "mf-settled-rail",
			grow = true,
			gap = "none",
			style = { background = theme.sidebar },
			-- Top Search + Unread toggle + New Agent
			ui.row {
				align = "center",
				gap = "small",
				padding = "small",
				ui.row {
					grow = true,
					ui.input {
						id = "settled-search",
						value = state.query,
						placeholder = "Filter agents, branches…",
						change = { query = true },
						keys = { escape = { clear_query = true } },
					},
				},
				ui.row {
					class = "mf-chip",
					shrink = false,
					cursor = "pointer",
					msg = { toggle_unread = true },
					tooltip = "Show unread & blocked only",
					style = {
						padding = { x = 7, y = 5 },
						radius = 7,
						border = "all",
						border_color = if state.unread_only then theme.accent else theme.active,
						background = if state.unread_only then theme.accent else theme.surface,
					},
					ui.text { "●", size = "small", style = { color = if state.unread_only then theme.on_accent else (theme.unread or theme.accent) } },
				},
				ui.row {
					class = "mf-chip",
					shrink = false,
					cursor = "pointer",
					msg = { command = "new_worktree" },
					to = SHEPRD,
					tooltip = "New worktree + agent",
					style = { padding = { x = 7, y = 5 }, radius = 7, border = "all", border_color = theme.active, background = theme.surface },
					ui.text { "+", size = "small", weight = "bold" },
				},
			},
			-- Horizontal Project Filter Strip
			ui.row {
				gap = "small",
				scroll = "x",
				shrink = false,
				style = { padding = { x = 8, bottom = 8 }, border = "bottom", border_color = theme.active },
				table.unpack(chips),
			},
			-- Scrollable Active 3-line cards + Settled 1-line history
			ui.column {
				grow = true,
				scroll = true,
				gap = "small",
				padding = "small",
				table.unpack(cards),
			},
			-- Compact footer summary
			ui.row {
				align = "center",
				justify = "between",
				shrink = false,
				style = { padding = { x = 10, y = 6 }, border = "top", border_color = theme.active },
				ui.text { `{#active_items} active · {#settled_items} settled`, size = "small", tone = "muted" },
				ui.text { `{#(sheprd.devices or {})} hosts`, size = "small", tone = "muted" },
			},
		}
	end,
}
