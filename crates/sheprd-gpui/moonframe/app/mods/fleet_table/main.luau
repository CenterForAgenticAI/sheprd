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

local function shorten_path(path: string?): string?
	if type(path) ~= "string" or path == "" then return nil end
	local shortened = string.gsub(path, "^/Users/[^/]+/", "~/")
	shortened = string.gsub(shortened, "^/home/[^/]+/", "~/")
	return shortened
end

local function clamp_row_lines(val: any): number
	if val == 2 or val == 3 then return val end
	return 1
end

local function is_redundant_with(candidate: string?, base: string, harness: string): boolean
	if type(candidate) ~= "string" or candidate == "" then return true end
	local c = string.lower(candidate)
	local b = string.lower(base)
	local h = string.lower(harness)
	if c == b or c == h then return true end
	-- Strip leading "<harness>: " or "<harness> · " prefix when comparing against title.
	local stripped = c
	if #h > 0 and string.sub(c, 1, #h) == h then
		local rest = string.sub(c, #h + 1)
		local after_sep = string.match(rest, "^[:%s·%-]+(.*)$")
		if after_sep then stripped = after_sep end
	end
	stripped = string.gsub(stripped, "^%s+", "")
	if stripped == "" or stripped == b then return true end
	-- Also treat truncated prefixes (e.g. tab capped at 30 chars) as redundant with title.
	local clean_s = string.gsub(stripped, "[…%.]+$", "")
	local clean_b = string.gsub(b, "[…%.]+$", "")
	if #clean_s >= 6 and (string.sub(clean_b, 1, #clean_s) == clean_s or string.sub(clean_s, 1, #clean_b) == clean_b) then
		return true
	end
	return false
end

local function secondary_lines(a, ws, title: string, harness: string, proj: string): (string, string)
	local candidates = {}
	local seen = { [string.lower(title)] = true }
	local function push(val: string?)
		if type(val) ~= "string" or val == "" then return end
		local key = string.lower(val)
		if seen[key] then return end
		seen[key] = true
		table.insert(candidates, val)
	end
	if ws and ws.note and ws.note ~= "" and not is_redundant_with(ws.note, title, harness) then
		push(ws.note)
	end
	if ws and ws.origin and ws.origin.title and ws.origin.title ~= "" and not is_redundant_with(ws.origin.title, title, harness) then
		local id = ws.origin.identifier
		local text = if type(id) == "string" and id ~= "" then `{id} · {ws.origin.title}` else ws.origin.title
		push(text)
	end
	if a.pane_name and not is_redundant_with(a.pane_name, title, harness) then
		push(a.pane_name)
	end
	if a.tab and not is_redundant_with(a.tab, title, harness) then
		push(`Tab: {a.tab}`)
	end
	local ws_lbl = (ws and ws.label) or a.workspace_label
	if ws_lbl and ws_lbl ~= "" and ws_lbl ~= proj and not is_random_slug(ws_lbl) and not is_redundant_with(ws_lbl, title, harness) then
		push(ws_lbl)
	end
	local folder = shorten_path(ws and ws.local_folder)
	if folder then push(folder) end
	local line2 = candidates[1] or (if ws and ws.linked then "Linked worktree" else "Main checkout")
	local line3 = candidates[2] or folder or `{a.host or (ws and ws.host) or "Local"} / {ws_lbl or a.workspace or "—"}`
	if line3 == line2 then
		line3 = candidates[3] or `{a.host or (ws and ws.host) or "Local"} / {ws_lbl or a.workspace or "—"}`
	end
	return line2, line3
end

local function git_sub_label(ws, raw_branch: string, random_branch: boolean): string
	local parts = {}
	if ws and type(ws.ahead) == "number" and ws.ahead > 0 then table.insert(parts, `↑{ws.ahead}`) end
	if ws and type(ws.behind) == "number" and ws.behind > 0 then table.insert(parts, `↓{ws.behind}`) end
	if ws and ws.shared_with and ws.shared_with ~= "" then table.insert(parts, `shared · {ws.shared_with}`) end
	if #parts > 0 then return table.concat(parts, " ") end
	if random_branch and raw_branch ~= "" then return raw_branch end
	if ws and ws.linked then return "linked worktree" end
	return "main checkout"
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			query = previous and previous.query or "",
			status = previous and previous.status or "all",
			row_lines = clamp_row_lines(previous and previous.row_lines),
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
		elseif msg.row_lines == 1 or msg.row_lines == 2 or msg.row_lines == 3 then
			state.row_lines = msg.row_lines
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
		local row_lines = clamp_row_lines(state.row_lines)
		local ws_by = {}
		for _, dev in sheprd.devices or {} do
			for _, ws in dev.workspaces or {} do
				ws_by[`{ws.endpoint or dev.id or "local"}/{ws.id}`] = ws
			end
		end
		for _, ws in sheprd.workspaces or {} do
			ws_by[`{ws.endpoint or "local"}/{ws.id}`] = ws
		end

		local filtered = {}
		for _, a in sheprd.agents or {} do
			local ws = ws_by[`{a.endpoint or "local"}/{a.workspace or ""}`]
			local proj = (ws and ws.project_name) or a.project_name or (ws and ws.repo) or "—"
			local title = smart_agent_title(a, ws)
			local harness = harness_name(a)
			local raw_branch = (ws and ws.branch) or ""
			local random_branch = is_random_slug(raw_branch)
			local branch_display = if raw_branch == "" then "—" elseif random_branch then "worktree" else raw_branch
			local base_host = (ws and ws.host) or a.host or "Local"
			local backend_raw = (ws and ws.backend_label) or a.backend_label
			local backend_tag = if (ws and ws.show_backend) or a.show_backend then backend_raw else nil
			local host = if backend_tag then `{base_host} · {backend_tag}` else base_host
			local st = a.status or "idle"
			local hay = string.lower(`{proj} {title} {raw_branch} {a.name or ""} {a.pane_name or ""} {a.tab or ""} {host} {st} {(ws and ws.pr) or ""} {(ws and ws.note) or ""} {(ws and ws.local_folder) or ""}`)
			local ok_q = q == "" or string.find(hay, q, 1, true) ~= nil
			local ok_s = state.status == "all" or st == state.status

			if ok_q and ok_s then
				table.insert(filtered, {
					a = a,
					ws = ws,
					proj = proj,
					title = title,
					harness = harness,
					raw_branch = raw_branch,
					random_branch = random_branch,
					branch_display = branch_display,
					base_host = base_host,
					backend_raw = backend_raw,
					host = host,
					st = st,
				})
			end
		end

		local function render_row(i)
			local r = filtered[i]
			local a = r.a
			local ws = r.ws
			local proj = r.proj
			local title = r.title
			local harness = r.harness
			local raw_branch = r.raw_branch
			local random_branch = r.random_branch
			local branch_display = r.branch_display
			local base_host = r.base_host
			local backend_raw = r.backend_raw
			local host = r.host
			local st = r.st
			local st_col = (theme.status and theme.status[st]) or theme.muted
			local primary_row = ui.row {
				align = "center",
				gap = "small",
				shrink = false,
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
				ui.row { width = 100, shrink = false, ui.text { harness, size = "small", tone = "muted", truncate = true } },
				ui.row { width = 80, shrink = false, ui.text { host, size = "small", tone = "muted", truncate = true } },
				ui.row { width = 120, shrink = false, gap = "small", align = "center",
					if ws and ws.added then ui.text { fmt_diff(ws.added, "+"), size = "small", style = { color = theme.added or theme.success } } elseif ws and ws.dirty then ui.text { "● dirty", size = "small", style = { color = theme.warning } } else ui.text { "—", size = "small", tone = "muted" },
					if ws and ws.removed then ui.text { fmt_diff(ws.removed, "-"), size = "small", style = { color = theme.removed or theme.danger } } else false,
					if ws and type(ws.ahead) == "number" and ws.ahead > 0 then ui.text { `↑{ws.ahead}`, size = "small", tone = "muted" } else false,
				},
				ui.row { width = 72, shrink = false, justify = "end",
					if ws and ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else ui.text { "—", size = "small", tone = "muted" },
				},
			}

			local row_children = { primary_row }
			if row_lines >= 2 then
				local line2_text, line3_text = secondary_lines(a, ws, title, harness, proj)
				local state_sub = if a.state and a.state ~= "" and string.lower(a.state) ~= st then a.state
					elseif ws and ws.linked then "worktree"
					else "main"
				local ws_lbl = (ws and ws.label) or a.workspace_label or ""
				local clean_tab = if a.tab and not is_redundant_with(a.tab, title, harness) then a.tab else nil
				local proj_sub = if ws_lbl ~= "" and ws_lbl ~= proj and not is_random_slug(ws_lbl) and not is_redundant_with(ws_lbl, title, harness) then ws_lbl
					elseif clean_tab then clean_tab
					else ""
				local branch_sub = git_sub_label(ws, raw_branch, random_branch)
				local harness_sub = backend_raw or (if a.core then "H2" else "H1")
				local host_sub = if a.endpoint and a.endpoint ~= "" and string.lower(a.endpoint) ~= string.lower(base_host) then a.endpoint else ""
				local flags = {}
				if a.unread then table.insert(flags, "unread") end
				if a.drafted then table.insert(flags, "draft") end
				if ws and ws.muted then table.insert(flags, "muted") end
				if ws and ws.dormant then table.insert(flags, "dormant") end
				if ws and ws.teleported then table.insert(flags, "teleported") end
				local flag_text = table.concat(flags, " · ")

				table.insert(row_children, ui.row {
					align = "center",
					gap = "small",
					shrink = false,
					style = { opacity = 0.82 },
					ui.row { width = 92, shrink = false, ui.text { state_sub, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 124, shrink = false, ui.text { proj_sub, size = "small", tone = "muted", truncate = true } },
					ui.row { grow = true, ui.text { line2_text, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 180, shrink = false, ui.text { branch_sub, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 100, shrink = false, ui.text { harness_sub, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 80, shrink = false, ui.text { host_sub, size = "small", tone = "muted", truncate = true } },
					ui.row { width = 192, shrink = false, justify = "end",
						ui.text { flag_text, size = "small", tone = "muted", truncate = true },
					},
				})

				if row_lines >= 3 then
					local focus_sub = if a.focused then "focused"
						elseif a.unread then "new reply"
						elseif ws and ws.dirty then "uncommitted"
						else ""
					local backend_long = if backend_raw == "tmux" then "tmux"
						elseif a.core then "Herdr 2"
						else "Herdr 1"
					local tab_or_backend = if clean_tab and clean_tab ~= proj_sub then `tab: {clean_tab}` else backend_long
					local branch_line3 = if raw_branch ~= "" and raw_branch ~= branch_display and raw_branch ~= branch_sub then raw_branch
						elseif ws and ws.shared_checkout then `shared ({ws.shared_checkout})`
						else ""
					local pane_sub = if a.pane and a.pane ~= "" then a.pane else ""
					local diff_line3 = if ws and type(ws.behind) == "number" and ws.behind > 0 then `↓{ws.behind} behind`
						elseif ws and ws.local_counts then "local diff"
						else ""

					table.insert(row_children, ui.row {
						align = "center",
						gap = "small",
						shrink = false,
						style = { opacity = 0.66 },
						ui.row { width = 92, shrink = false, ui.text { focus_sub, size = "small", tone = "muted", truncate = true } },
						ui.row { width = 124, shrink = false, ui.text { tab_or_backend, size = "small", tone = "muted", truncate = true } },
						ui.row { grow = true, ui.text { line3_text, size = "small", tone = "muted", truncate = true } },
						ui.row { width = 180, shrink = false, ui.text { branch_line3, size = "small", tone = "muted", truncate = true } },
						ui.row { width = 100, shrink = false, ui.text { pane_sub, size = "small", tone = "muted", truncate = true } },
						ui.row { width = 80, shrink = false, ui.text { "", size = "small", tone = "muted", truncate = true } },
						ui.row { width = 192, shrink = false, justify = "end",
							ui.text { diff_line3, size = "small", tone = "muted", truncate = true },
						},
					})
				end
			end

			return ui.column {
				key = `fl_{i}`,
				grow = true,
				gap = "none",
				msg = { open_agent = { pane = a.pane, endpoint = a.endpoint } },
				style = {
					gap = if row_lines > 1 then 2 else 0,
					padding = { x = 12, y = if row_lines == 3 then 8 else 7 },
					background = if a.focused then theme.active else nil,
					border = "bottom",
					border_color = theme.active,
				},
				table.unpack(row_children),
			}
		end
		local row_h = if row_lines == 1 then 34 elseif row_lines == 2 then 54 else 74

		local function pill(id, lbl)
			local on = state.status == id
			return ui.row {
				shrink = false,
				msg = { status = id },
				style = { padding = { x = 9, y = 4 }, radius = 7, background = if on then theme.accent else theme.surface, border = "all", border_color = if on then theme.accent else theme.active },
				ui.text { lbl, size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
			}
		end

		local function row_pill(n: number)
			local on = row_lines == n
			return ui.row {
				shrink = false,
				msg = { row_lines = n },
				tooltip = if n == 1 then "1 row per agent (compact)"
					elseif n == 2 then "2 rows per agent (with context)"
					else "3 rows per agent (detailed)",
				style = {
					padding = { x = 8, y = 4 },
					radius = 7,
					background = if on then theme.accent else theme.surface,
					border = "all",
					border_color = if on then theme.accent else theme.active,
				},
				ui.text { tostring(n), size = "small", weight = "semibold", style = { color = if on then theme.on_accent else theme.foreground } },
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
				ui.row { width = 1, height = 16, shrink = false, style = { background = theme.active } },
				ui.row {
					align = "center",
					gap = "none",
					shrink = false,
					style = { gap = 4 },
					ui.text { "Rows", size = "small", tone = "muted" },
					row_pill(1),
					row_pill(2),
					row_pill(3),
				},
				ui.spacer(),
				ui.text { `{#filtered} rows`, size = "small", tone = "muted" },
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
			ui.list {
				id = "fleet-rows",
				grow = true,
				count = #filtered,
				row_height = row_h,
				row = render_row,
			},
		}
	end,
}
