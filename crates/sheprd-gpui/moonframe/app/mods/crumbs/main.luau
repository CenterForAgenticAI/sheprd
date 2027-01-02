-- The space shown, named in the Agent View's header as the phone apps name it
-- over a chat: project › space, and its pull request.
--   • The space opens a card: its branch, computer, pull request, changes and
--     agents, and what can be started or closed there
--   • The project opens a list to jump to a sibling worktree or any space
-- As the header narrows the pull request goes first (the card has it), then
-- the project; a long name is cut in its middle, so both ends still read.

local SHEPRD = "provider:sheprd"

local SIZE = 13
-- Roughly a semibold character at SIZE. What is still too wide truncates.
local CHAR = 7.4
-- Below this many characters the space's name gives up its neighbors' room.
local LEAST_NAME = 12
-- Reserve a compact project label first, then let it use any spare width.
local COMPACT_PROJECT = 18
-- The most spaces the list draws; typing finds the rest.
local MOST_ROWS = 60

local AGENT_ICONS = {
	amp = true, claude = true, codex = true, copilot = true, cursor = true, droid = true,
	gemini = true, grok = true, kiro = true, opencode = true, qwen = true,
}

local function filled(s: any): string?
	if type(s) == "string" and s ~= "" then return s end
	return nil
end

-- A generated name without its folder: `worktree/misty-marsh-d3d6` and
-- `worktree-misty-marsh-d3d6` are `misty-marsh-d3d6`.
local function short_name(name: string): string
	local rest = string.match(name, "^worktree[/%-](.+)$")
	return rest or name
end

local function is_break(c: string?): boolean
	return c == "-" or c == "_" or c == "/" or c == " " or c == "."
end

-- `text` in at most `most` characters, cut in the middle: between words when
-- that keeps most of the room in use, else through one.
local function cut_middle(text: string, most: number): string
	local n = utf8.len(text)
	if not n or n <= most then return text end
	local chars = {}
	for _, code in utf8.codes(text) do table.insert(chars, utf8.char(code)) end
	local keep = math.max(most - 1, 4)
	local head, from = math.ceil(keep / 2), n - math.floor(keep / 2) + 1
	local best = keep * 0.6
	for last = 3, math.min(keep - 3, n - 1) do
		if is_break(chars[last + 1]) and not is_break(chars[last]) then
			for first = n - (keep - last) + 1, n - 2 do
				if first > last + 1 and is_break(chars[first - 1]) and not is_break(chars[first]) then
					-- The most text, and of that the evenest ends.
					local tail = n - first + 1
					local score = last + tail - math.abs(last - tail) / 4
					if score > best then
						best, head, from = score, last, first
					end
				end
			end
		end
	end
	return `{table.concat(chars, "", 1, head)}…{table.concat(chars, "", from, n)}`
end

local function project_of(ws): (string, string)
	local name = filled(ws.project_name) or filled(ws.repo) or filled(ws.label) or "Project"
	return filled(ws.project_id) or filled(ws.repo) or name, name
end

local function space_name(ws): string
	local name = short_name(filled(ws.label) or filled(ws.branch) or "space")
	local _, project = project_of(ws)
	-- A project's own checkout is named after it; its branch says more.
	local branch = filled(ws.branch)
	if name == project and branch then return short_name(branch) end
	return name
end

-- Every space listed, the selected device's first, each once.
local function all_spaces(sheprd)
	local out, seen = {}, {}
	local function add(ws, dev)
		local endpoint = ws.endpoint or (dev and dev.id) or "local"
		local key = `{endpoint}/{ws.id}`
		if ws.id and not seen[key] then
			seen[key] = true
			table.insert(out, { ws = ws, endpoint = endpoint, key = key })
		end
	end
	for _, ws in sheprd.workspaces or {} do add(ws, nil) end
	for _, dev in sheprd.devices or {} do
		for _, ws in dev.workspaces or {} do add(ws, dev) end
		-- What the sidebar folds away: fewer fields, so after the full rows.
		for _, ws in dev.search or {} do add(ws, dev) end
	end
	return out
end

-- The first workspace listed as focused: the selected device's own come first.
local function shown_space(spaces)
	for _, space in ipairs(spaces) do
		if space.ws.focused == true then return space end
	end
	return nil
end

local function agents_by_space(sheprd)
	local out = {}
	for _, a in sheprd.agents or {} do
		local key = `{a.endpoint or "local"}/{a.workspace or ""}`
		out[key] = out[key] or {}
		table.insert(out[key], a)
	end
	return out
end

local function device_label(sheprd, endpoint: string): (string, boolean)
	for _, dev in sheprd.devices or {} do
		if dev.id == endpoint then return dev.label or endpoint, dev.connected ~= false end
	end
	return if endpoint == "local" then "Local" else endpoint, true
end

local function status_of(a): (string, string)
	local status = a.status or "idle"
	if status == "blocked" then return "blocked", "Needs you" end
	if status == "working" then return "working", "Working" end
	if status == "done" or a.unread then return "done", "Done" end
	return "idle", "Idle"
end

local function dot(color: string?)
	return ui.row { width = 8, height = 8, shrink = false, style = { radius = 4, background = color } }
end

local function rule(theme)
	return ui.row { height = 1, shrink = false, style = { background = theme.active, margin = { y = 5 } } }
end

local function heading(text: string)
	return ui.row {
		shrink = false,
		style = { padding = { left = 10, top = 4, bottom = 3 } },
		ui.text { text, size = 12, weight = "semibold", tone = "muted" },
	}
end

-- One line of the card: an icon or mark, its text, and what ends it.
local function line(props)
	return ui.row {
		class = if props.msg then "sheprd-crumb-item" else nil,
		height = 30, shrink = false,
		align = "center",
		cursor = if props.msg then "pointer" else nil,
		msg = props.msg,
		tooltip = props.tooltip,
		style = { gap = 9, padding = { x = 10, y = 0 }, radius = 7 },
		props.mark or ui.icon { props.icon, size = 15, tone = "muted", style = if props.color then { color = props.color } else nil },
		ui.row { grow = true, ui.text { props.text, size = SIZE, weight = props.weight, truncate = true } },
		table.unpack(props.ends or {}),
	}
end

local function quiet(text: string)
	return ui.text { text, size = 12, tone = "muted" }
end

-- Sends `message` to Sheprd and closes what is open.
local function go(message)
	return { go = message }
end

local function button(icon: string, text: string, message, theme)
	return ui.row {
		class = "sheprd-crumb-item",
		grow = true, height = 28,
		align = "center", justify = "center",
		cursor = "pointer",
		msg = go(message),
		style = { gap = 6, radius = 7, border = "all", border_color = theme.active },
		ui.icon { icon, size = 14, tone = "muted" },
		ui.text { text, size = SIZE },
	}
end

local function link(text: string, message, color: string?)
	return ui.row {
		class = "sheprd-link",
		shrink = false,
		cursor = "pointer",
		msg = go(message),
		ui.text { text, size = 12, style = if color then { color = color } else nil },
	}
end

-- `narrow`: the header has no room for the project, so the card opens the list.
local function card(space, sheprd, agents, theme, narrow: boolean)
	local ws = space.ws
	local _, project = project_of(ws)
	local host, connected = device_label(sheprd, space.endpoint)
	local statuses = theme.status or {}
	local rows = {}

	if filled(ws.branch) then
		local ends = {}
		if (tonumber(ws.ahead) or 0) > 0 then table.insert(ends, quiet(`↑{ws.ahead}`)) end
		if (tonumber(ws.behind) or 0) > 0 then table.insert(ends, quiet(`↓{ws.behind}`)) end
		table.insert(rows, line { icon = "git-branch", text = ws.branch, tooltip = ws.branch, ends = ends })
	end
	table.insert(rows, line {
		icon = "monitor",
		text = host,
		ends = { dot(if connected then theme.success else theme.muted), quiet(if connected then "Connected" else "Offline") },
	})
	if filled(ws.pr) then
		table.insert(rows, line {
			icon = "git-pull-request",
			color = ws.pr_color,
			text = `Pull request {ws.pr}`,
			msg = go({ open_pull_request = ws.id, endpoint = space.endpoint }),
			ends = { ui.icon { "external-link", size = 13, tone = "muted" } },
		})
	end
	if filled(ws.branch) then
		local ends = {}
		if filled(ws.added) or filled(ws.removed) then
			local added = string.gsub(ws.added or "0", "^%+", "")
			local removed = string.gsub(ws.removed or "0", "^[%-−]", "")
			table.insert(ends, ui.text { `+{added}`, size = 12, style = { color = theme.added } })
			table.insert(ends, ui.text { `−{removed}`, size = 12, style = { color = theme.removed } })
		elseif ws.dirty then
			table.insert(ends, quiet("Uncommitted"))
		end
		table.insert(ends, ui.icon { "chevron-right", size = 13, tone = "muted" })
		table.insert(rows, line { icon = "diff", text = "Changes", msg = go({ command = "review_changes" }), ends = ends })
		table.insert(rows, line { icon = "file-search", text = "Go to file", msg = go({ command = "go_to_file" }), ends = { ui.icon { "chevron-right", size = 13, tone = "muted" } } })
	end
	table.insert(rows, line { icon = "bot", text = "Automations", msg = go({ panel = "automations" }), ends = { ui.icon { "chevron-right", size = 13, tone = "muted" } } })

	if narrow then
		table.insert(rows, line { icon = "search", text = "Go to another space…", msg = { open = "project" } })
	end

	local here = agents[space.key] or {}
	local agent_rows = {}
	for _, a in ipairs(here) do
		local status, words = status_of(a)
		table.insert(agent_rows, line {
			icon = if a.kind and AGENT_ICONS[a.kind] then `agent-{a.kind}` else "bot",
			text = filled(a.title) or filled(a.name) or "Agent",
			weight = if a.focused then "semibold" else nil,
			msg = go({ focus_pane = a.pane, endpoint = a.endpoint }),
			ends = { quiet(words), dot(statuses[status]) },
		})
	end

	return ui.column {
		gap = "none",
		scroll = "y",
		max_height = 560,
		style = { padding = { x = 6, y = 8 }, radius = 12, background = theme.background, border = "all", border_color = theme.active },
		ui.row {
			shrink = false,
			align = "center",
			style = { gap = 10, padding = { x = 10, top = 2, bottom = 6 } },
			ui.icon { "layers", size = 18, style = { color = theme.accent } },
			ui.column {
				grow = true,
				style = { gap = 1 },
				ui.text { space_name(ws), size = 14, weight = "semibold", lines = 3 },
				ui.text { if ws.linked then `{project} · worktree` else project, size = 12, tone = "muted", truncate = true },
			},
			ui.row {
				class = "sheprd-crumb-item",
				width = 26, height = 26, shrink = false,
				align = "center", justify = "center",
				cursor = "pointer",
				tooltip = "Rename space",
				msg = go({ command = "rename_workspace" }),
				style = { radius = 7 },
				ui.icon { "pencil", size = 14, tone = "muted" },
			},
		},
		ui.column { gap = "none", shrink = false, table.unpack(rows) },
		rule(theme),
		if #agent_rows > 0 then heading(if #agent_rows == 1 then "1 agent" else `{#agent_rows} agents`) else false,
		ui.column { gap = "none", shrink = false, table.unpack(agent_rows) },
		ui.row {
			shrink = false,
			style = { gap = 6, padding = { x = 6, y = 6 } },
			button("sparkles", "New agent", { new_chat = true }, theme),
			button("terminal", "New terminal", { command = "new_tab" }, theme),
		},
		rule(theme),
		ui.row {
			shrink = false,
			justify = "between",
			style = { padding = { x = 10, top = 2, bottom = 2 } },
			link("Close space", { command = "close_workspace" }),
			if ws.linked then link("Delete worktree…", { command = "remove_worktree" }, theme.danger) else false,
		},
	}
end

local function matches(space, host: string, query: string): boolean
	local ws = space.ws
	local _, project = project_of(ws)
	local text = string.lower(`{space_name(ws)} {ws.label or ""} {ws.branch or ""} {project} {host} {ws.pr or ""}`)
	for word in string.gmatch(string.lower(query), "%S+") do
		if not string.find(text, word, 1, true) then return false end
	end
	return true
end

-- Whether both are of one project. A device's own rows carry no project id,
-- so those go by its name.
local function same_project(a, b): boolean
	if filled(a.project_id) and filled(b.project_id) then return a.project_id == b.project_id end
	local _, one = project_of(a)
	local _, other = project_of(b)
	return one == other
end

-- The spaces the list shows: the shown one's project first, then the rest.
local function listed(spaces, current, sheprd, query: string)
	local mine, others = {}, {}
	for _, space in ipairs(spaces) do
		if matches(space, (device_label(sheprd, space.endpoint)), query) then
			table.insert(if current and same_project(current.ws, space.ws) then mine else others, space)
		end
	end
	return mine, others
end

local function agents_line(agents): string
	local waiting = 0
	for _, a in ipairs(agents) do
		if a.status == "blocked" then waiting += 1 end
	end
	if waiting > 0 then return if waiting == 1 then "1 agent needs you" else `{waiting} agents need you` end
	if #agents == 0 then return "No agents" end
	return if #agents == 1 then "1 agent" else `{#agents} agents`
end

local function space_row(space, current, sheprd, agents, theme, project: string?)
	local ws = space.ws
	local on = current ~= nil and current.key == space.key
	local host = (device_label(sheprd, space.endpoint))
	local detail = agents_line(agents[space.key] or {})
	return ui.row {
		class = "sheprd-crumb-item",
		height = 42, shrink = false,
		align = "center",
		cursor = "pointer",
		msg = go({ focus_workspace = ws.id, endpoint = space.endpoint }),
		style = { gap = 9, padding = { x = 10, y = 0 }, radius = 7, background = if on then theme.active else nil },
		dot((theme.status or {})[ws.agent_status] or theme.muted),
		ui.column {
			grow = true,
			gap = "none",
			ui.text { cut_middle(space_name(ws), if filled(ws.pr) then 32 else 38), size = SIZE, weight = "semibold", truncate = true, tooltip = space_name(ws) },
			ui.text { if project then `{project} · {detail} · {host}` else `{detail} · {host}`, size = 12, tone = "muted", truncate = true },
		},
		if filled(ws.pr) then ui.text { ws.pr, size = 12, weight = "semibold", style = { color = ws.pr_color } } else false,
		if on then ui.icon { "check", size = 14, style = { color = theme.accent } } else false,
	}
end

local function switcher(state, spaces, current, sheprd, agents, theme)
	local mine, others = listed(spaces, current, sheprd, state.query)
	local name = if current then (select(2, project_of(current.ws))) else "Project"
	local rows = {}
	if #mine > 0 then table.insert(rows, heading(name)) end
	for _, space in ipairs(mine) do
		if #rows > MOST_ROWS then break end
		table.insert(rows, space_row(space, current, sheprd, agents, theme, nil))
	end
	if #others > 0 then table.insert(rows, heading("Other projects")) end
	for _, space in ipairs(others) do
		if #rows > MOST_ROWS then break end
		table.insert(rows, space_row(space, current, sheprd, agents, theme, (select(2, project_of(space.ws)))))
	end
	local first = mine[1] or others[1]
	if #mine + #others == 0 then table.insert(rows, heading("No space matches")) end
	if #mine + #others > MOST_ROWS then table.insert(rows, heading("Type to find more")) end
	return ui.column {
		gap = "none",
		style = { padding = { x = 6, y = 6 }, radius = 12, background = theme.background, border = "all", border_color = theme.active },
		ui.input {
			id = "crumbs-search",
			value = state.query,
			placeholder = "Go to a space…",
			focus = true,
			change = { query = true },
			submit = if first then go({ focus_workspace = first.ws.id, endpoint = first.endpoint }) else nil,
		},
		ui.column { gap = "none", scroll = "y", max_height = 420, style = { padding = { top = 4 } }, table.unpack(rows) },
		rule(theme),
		line { icon = "plus", text = `New worktree in {name}`, msg = go({ command = "new_worktree" }) },
	}
end

local function crumb(kind: string, open: boolean, width: number, content, theme, ...)
	return ui.popover {
		class = "sheprd-crumb-menu",
		open = open,
		dismiss = { close = true },
		side = "bottom",
		align = "start",
		gap = 4,
		width = width,
		keys = { escape = { close = true } },
		content = content or ui.row {},
		ui.row {
			class = "sheprd-crumb-item",
			height = 24, shrink = false,
			align = "center",
			cursor = "pointer",
			msg = { open = kind },
			style = { gap = 5, padding = { x = 6, y = 0 }, radius = 7, background = if open then theme.active else nil },
			...,
		},
	}
end

return mod {
	init = function(previous)
		return { open = nil, query = "", width = previous and previous.width or 300 }
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.measured then
			state.width = msg.width or state.width
		elseif msg.open then
			state.open = if state.open == msg.open then nil else msg.open
			state.query = ""
		elseif msg.query then
			state.query = msg.value or ""
		elseif msg.close then
			state.open = nil
		elseif msg.go then
			state.open = nil
			return state, { { to = SHEPRD, msg = msg.go } }
		end
	end,

	view = function(state, app)
		local sheprd = app.sheprd or {}
		local theme = app.sheprd_theme or {}
		local spaces = all_spaces(sheprd)
		local current = shown_space(spaces)
		local holder = {
			grow = true,
			height = 34,
			align = "center",
			gap = "none",
			scroll = "x",
			scrollbar = false,
			measure = { measured = true },
		}
		if not current then return ui.row(holder) end

		local ws = current.ws
		local _, project = project_of(ws)
		local name = space_name(ws)
		local name_length = utf8.len(name) or #name
		local compact = cut_middle(project, COMPACT_PROJECT)
		local compact_length = utf8.len(compact) or #compact
		-- What each part takes beside its text: icons, gaps and padding.
		local room = state.width - 44
		local project_room = compact_length * CHAR + 42
		local pr = filled(ws.pr)
		local pr_room = if pr then #pr * CHAR + 34 else 0
		local least = math.min(name_length, LEAST_NAME) * CHAR
		local shows_project = room - project_room >= least
		if shows_project then room -= project_room end
		local shows_pr = pr ~= nil and shows_project and room - pr_room >= least
		if shows_pr then room -= pr_room end
		local available = math.floor(room / CHAR)
		local shown = if available < 5 then nil else cut_middle(name, available)
		local agents = if state.open then agents_by_space(sheprd) else {}

		if shows_project then
			local open = state.open == "project"
			local budget = compact_length + available - name_length
			local shown_project = if budget > COMPACT_PROJECT then cut_middle(project, budget) else compact
			table.insert(holder, crumb("project", open, 360, if open then switcher(state, spaces, current, sheprd, agents, theme) else nil, theme,
				ui.text { shown_project, size = SIZE, tooltip = project },
				ui.icon { "chevron-down", size = 11, tone = "muted" }
			))
			table.insert(holder, ui.text { "›", size = SIZE, tone = "muted", style = { padding = { x = 2, y = 0 } } })
		end
		local listing = state.open == "project" and not shows_project
		local open = state.open == "space" or listing
		local content = if listing then switcher(state, spaces, current, sheprd, agents, theme)
			elseif open then card(current, sheprd, agents, theme, not shows_project)
			else nil
		table.insert(holder, crumb("space", open, if listing then 360 else 340, content, theme,
			ui.icon { "layers", size = 14, tooltip = name, style = { color = theme.accent } },
			if shown then ui.text { shown, size = SIZE, weight = "semibold", tooltip = name } else false,
			ui.icon { "chevron-down", size = 11, tone = "muted" }
		))
		if shows_pr then
			table.insert(holder, ui.row {
				class = "sheprd-crumb-item",
				height = 24, shrink = false,
				align = "center",
				cursor = "pointer",
				tooltip = `Open pull request {pr}`,
				msg = go({ open_pull_request = ws.id, endpoint = current.endpoint }),
				style = { gap = 4, padding = { x = 6, y = 0 }, radius = 7 },
				ui.icon { "git-pull-request", size = 13, style = { color = ws.pr_color } },
				ui.text { pr, size = 12, weight = "semibold", style = { color = ws.pr_color } },
			})
		end
		return ui.row(holder)
	end,
}
