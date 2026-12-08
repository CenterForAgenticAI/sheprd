-- The right pane: the focused worktree and the agents in it. Open it from
-- Details in the title bar.
local commit_graph = use "commit-graph"

local MATERIAL_EXT = {
	adoc = "asciidoc.png", asm = "assembly.png", astro = "astro.png", bash = "console.png",
	c = "c.png", cc = "cpp.png", cjs = "javascript.png", cpp = "cpp.png", cs = "csharp.png",
	css = "css.png", csv = "table.png", cxx = "cpp.png", dart = "dart.png", diff = "diff.png",
	ex = "elixir.png", exs = "elixir.png", fish = "console.png", gif = "image.png", go = "go.png",
	gql = "graphql.png", graphql = "graphql.png", h = "h.png", hpp = "hpp.png", html = "html.png",
	java = "java.png", js = "javascript.png", json = "json.png", jsonc = "json.png", jsx = "react.png",
	kt = "kotlin.png", lua = "lua.png", luau = "luau.png", md = "markdown.png", mdx = "mdx.png",
	mjs = "javascript.png", mp3 = "audio.png", mp4 = "video.png", pdf = "pdf.png", php = "php.png",
	plist = "xml.png", png = "image.png", ps1 = "powershell.png", py = "python.png", rb = "ruby.png",
	rs = "rust.png", rst = "markdown.png", sass = "sass.png", scss = "sass.png", sh = "console.png",
	sql = "database.png", svelte = "svelte.png", svg = "svg.png", swift = "swift.png", toml = "toml.png",
	ts = "typescript.png", tsx = "react_ts.png", txt = "document.png", vue = "vue.png", wasm = "webassembly.png",
	xml = "xml.png", yaml = "yaml.png", yml = "yaml.png", zig = "zig.png", zip = "zip.png", zsh = "console.png",
}

local MATERIAL_FILES = {
	[".env"] = "tune.png", [".env.local"] = "tune.png", [".gitignore"] = "git.png",
	[".gitmodules"] = "git.png", ["agents.md"] = "agent.png", ["changelog.md"] = "changelog.png",
	["dockerfile"] = "docker.png", ["go.mod"] = "go-mod.png", ["go.sum"] = "go-mod.png",
	["license"] = "license.png", ["license.md"] = "license.png", ["makefile"] = "makefile.png",
	["package-lock.json"] = "nodejs.png", ["package.json"] = "nodejs.png", ["pnpm-lock.yaml"] = "pnpm.png",
	["pyproject.toml"] = "python-misc.png", ["readme"] = "readme.png", ["readme.md"] = "readme.png",
	["requirements.txt"] = "python-misc.png", ["tsconfig.json"] = "tsconfig.png", ["yarn.lock"] = "yarn.png",
}

-- One line per row, whether a folder, a file or a change, so the list keeps
-- the same rhythm from top to bottom.
local ROW = 22

local function material_icon(path: string, material: any): string?
	if not material then return nil end
	local lower = string.lower(path)
	local base = string.match(lower, "([^/]+)$") or lower
	local icon = MATERIAL_FILES[base] or MATERIAL_EXT[string.match(base, "%.([^.]+)$") or ""]
	return if icon and material.icons[icon] then `{material.dir}/{icon}` else nil
end

local function material_folder(name: string?, open: boolean, material: any): string?
	local folders = material and material.folders
	if not folders then return nil end
	local index = if name then folders.names[string.lower(name)] else nil
	local pair = if index then folders.styles[index] else folders.root
	local icons = pair or folders.default or {}
	local icon = icons[if open then 2 else 1]
	return if icon then `{material.dir}/{icon}` else nil
end

local function material_image(src: string?)
	return if src then ui.image { src = src, fit = "contain", width = 16, height = 16 } else false
end

local function list_row()
	return ui.row {
		align = "center", gap = "small", height = ROW, shrink = false,
		style = { padding = { x = 8 } },
	}
end

local function choice(text, message, to, icon)
	local row = list_row()
	row.msg, row.to = message, to
	table.insert(row, material_image(icon) or ui.icon { "folder", size = "small" })
	table.insert(row, ui.text { text, truncate = true })
	return row
end

local function reveal_button(scope, path)
	return ui.row {
		class = "details-reveal",
		align = "center", gap = "small", padding = "small", shrink = false,
		msg = { scope = scope, reveal = path }, to = "provider:sheprd_details",
		tooltip = "Reveal in Finder",
		ui.icon { "folder", size = "small" },
		ui.text { "Reveal", size = "small", tone = "muted" },
	}
end

local function section_head(title, count)
	return ui.row {
		align = "center", gap = "small", shrink = false,
		style = { padding = { x = 8, y = 4 } },
		ui.text { title, weight = "semibold" },
		if count then ui.text { tostring(count), size = "small", tone = "muted" } else false,
	}
end

local function changed_file(name, path, added, removed, material)
	local row = list_row()
	table.insert(row, material_image(material_icon(path, material)) or ui.icon { "file", size = "small" })
	table.insert(row, ui.text { name, truncate = true })
	table.insert(row, ui.spacer())
	if added and added ~= "0" and added ~= "-" then
		table.insert(row, ui.text { `+{added}`, size = "small", tone = "muted" })
	end
	if removed and removed ~= "0" and removed ~= "-" then
		table.insert(row, ui.text { `-{removed}`, size = "small", tone = "muted" })
	end
	return row
end

local function files_pane(data, material)
	local rows = {}
	local provider = "provider:sheprd_details"
	table.insert(rows, ui.row {
		align = "center", gap = "small", shrink = false,
		style = { padding = { x = 8, y = 4 } },
		ui.row { grow = true, ui.text { if data.directory == "" then (data.scope or "Files") else data.directory, weight = "semibold", truncate = true } },
		reveal_button(data.scope, data.directory or ""),
	})
	if data.parent then
		table.insert(rows, choice("↑ Parent folder", { directory = data.parent, scope = data.scope }, provider, material_folder(nil, true, material)))
	end
	for _, file in data.files or {} do
		if file.dir then
			table.insert(rows, choice(file.name, { directory = file.relative, scope = data.scope }, provider, material_folder(file.name, false, material)))
		else
			table.insert(rows, changed_file(file.name, file.relative, file.added, file.removed, material))
		end
	end
	if #rows <= 1 then table.insert(rows, ui.text { "No files to show", tone = "muted" }) end
	return ui.column { grow = true, gap = "none", scroll = true, table.unpack(rows) }
end

local function changes_pane(git, data, material)
	local rows = {}
	table.insert(rows, section_head("Changes", if git.changes then #git.changes else nil))
	for _, change in git.changes or {} do
		local row = list_row()
		table.insert(row, material_image(material_icon(change.path, material)) or ui.icon { "file", size = "small" })
		table.insert(row, ui.text { change.status, size = "small" })
		table.insert(row, ui.row { grow = true, ui.text { change.path, size = "small", truncate = true } })
		if change.counts then
			table.insert(row, ui.text { `+{change.counts[1]} −{change.counts[2]}`, size = "small" })
		end
		table.insert(rows, row)
	end
	if not git.changes or #git.changes == 0 then
		table.insert(rows, ui.text { if git.changes then "Clean" else "Status unavailable", tone = "muted", style = { padding = { x = 8 } } })
	end
	return ui.column { grow = true, gap = "none", scroll = true, table.unpack(rows) }
end

local function history_pane(git)
	local commits = git.log or {}
	if #commits == 0 then
		return ui.column {
			grow = true, gap = "none",
			section_head("History", 0),
			ui.text { if git.log then "No commits" else "History unavailable", tone = "muted", style = { padding = { x = 8 } } },
		}
	end
	return ui.column {
		grow = true, gap = "none",
		section_head("History", #commits),
		ui.column {
			grow = true, scroll = true,
			commit_graph { commits = commits, compact = true, row_height = ROW },
		},
	}
end

local function shared_notice(focused)
	if not focused.shared_checkout then return false end
	local other = focused.shared_with or "another workspace"
	local text = if focused.shared_checkout == "contended"
		then `Agents work here and in {other} at once, in the same folder: their changes and commits can overwrite each other's.`
		else `This workspace works in the same folder as {other}: both see the same files, index, and branch.`
	return ui.column {
		gap = "small",
		ui.text { "Not a linked worktree", weight = "semibold", tone = if focused.shared_checkout == "contended" then "warning" else nil },
		ui.text { text, tone = "muted", wrap = true },
		choice("New worktree…", { command = "new_worktree" }, "provider:sheprd"),
	}
end

local function local_pane(tab, focused, data, material)
	if not focused.local_folder then return ui.text { "No local checkout", tone = "muted" } end
	if not data or data.scope ~= focused.local_folder then return ui.text { "Loading…", tone = "muted" } end
	if tab == "files" then
		return files_pane(data, material)
	end
	local git = data.git
	if not git then return ui.text { "No checkout found", tone = "muted" } end
	local rows = {}
	local provider = "provider:sheprd_details"
	if #data.repos > 1 then
		for _, repo in data.repos do
			table.insert(rows, choice(repo, { repository = repo, scope = data.scope }, provider, material_folder(nil, false, material)))
		end
	end
	table.insert(rows, ui.row {
		align = "center", gap = "small", shrink = false,
		style = { padding = { x = 8, y = 4 } },
		ui.row { grow = true, ui.text { git.path, weight = "bold", truncate = true } },
		reveal_button(data.scope, git.path),
	})
	table.insert(rows, ui.text { git.branch or "Unknown branch", tone = "muted", style = { padding = { x = 8, y = 2 } } })
	return ui.column {
		grow = true, gap = "none",
		ui.column { shrink = false, gap = "none", table.unpack(rows) },
		ui.column {
			grow = true,
			ui.vsplit {
				id = "details-git-sections",
				divider = true,
				ui.pane { size = 220, min = 96, changes_pane(git, data, material) },
				ui.pane { size = 280, min = 120, history_pane(git) },
			},
		},
	}
end

local STATUS_TONES = {
	blocked = "danger",
	done = "success",
	idle = "muted",
	unknown = "muted",
	working = "warning",
}

local function status_color(status: string?, theme: any): string
	local key = status or "unknown"
	local tint = theme.status and theme.status[key]
	if tint then return tint end
	if key == "blocked" then return theme.danger or "danger"
	elseif key == "working" then return theme.warning or "warning"
	elseif key == "done" then return theme.success or "success"
	end
	return theme.muted or "muted-foreground"
end

local function status_mark(status: string?, theme: any)
	local color = status_color(status, theme)
	if status == "working" then
		return ui.icon { "loader-circle", size = "small", spin = true, style = { color = color } }
	elseif status == "done" then
		return ui.icon { "circle-check", size = "small", style = { color = color } }
	end
	local size = if status == "blocked" then 8 elseif status == "idle" then 6 else 5
	return ui.row {
		width = size, height = size, shrink = false,
		style = {
			background = color,
			radius = size / 2,
			opacity = if status == "idle" then 0.55 else 1,
		},
	}
end

local function non_empty(value: any): string?
	return if type(value) == "string" and value ~= "" then value else nil
end

local function agent_title(agent: any): string
	return non_empty(agent.title)
		or non_empty(agent.pane_name)
		or non_empty(agent.tab)
		or non_empty(agent.name)
		or "Agent"
end

local function agent_activity(agent: any, title: string): string?
	local status = string.lower(agent.status or "")
	local title_lower = string.lower(title)
	local activity = non_empty(agent.activity)
	if activity then
		local lower = string.lower(activity)
		if lower ~= title_lower and lower ~= status then
			return activity
		end
	end
	local state = non_empty(agent.state)
	if state then
		local lower = string.lower(state)
		if lower ~= title_lower and lower ~= status then
			return state
		end
	end
	return nil
end

local function agent_card(agent: any, theme: any)
	local status = agent.status or "unknown"
	local title = agent_title(agent)
	local activity = agent_activity(agent, title)
	local focused = agent.focused == true
	local blocked = status == "blocked"
	local border_color = if focused
		then (theme.accent or theme.muted)
		elseif blocked and theme.danger then `{theme.danger}66`
		elseif theme.sidebar then `{theme.sidebar}00`
		else nil
	local background = if focused
		then (if theme.foreground then `{theme.foreground}14` else theme.active)
		else nil
	return ui.column {
		class = "details-agent",
		selected = focused,
		gap = "none",
		shrink = false,
		msg = { focus_pane = agent.pane, endpoint = agent.endpoint },
		context = { menu = "agent", pane = agent.pane, endpoint = agent.endpoint },
		to = "provider:sheprd",
		style = {
			gap = 3,
			padding = { x = 8, y = 6 },
			radius = 6,
			border = "all",
			border_color = border_color,
			background = background,
		},
		ui.row {
			align = "center",
			gap = "small",
			shrink = false,
			ui.row {
				width = 14, height = 14, shrink = false,
				align = "center", justify = "center",
				status_mark(status, theme),
			},
			ui.row {
				grow = true,
				ui.text {
					title,
					weight = if focused or agent.unread then "bold" else "semibold",
					truncate = true,
					style = { color = theme.foreground },
				},
			},
			if agent.drafted then ui.icon { "pencil", size = "small", tone = "muted" } else false,
			if agent.unread then ui.row {
				width = 6, height = 6, shrink = false,
				tooltip = "Unread",
				style = { background = theme.unread or theme.accent or "accent", radius = 3 },
			} else false,
			ui.badge { status, tone = STATUS_TONES[status] or "muted" },
		},
		if activity then ui.row {
			shrink = false,
			style = { padding = { left = 22 } },
			ui.text {
				activity,
				size = "small",
				tone = if blocked then "danger" else "muted",
				lines = 2,
				style = { color = if blocked then nil else theme.subtext },
			},
		} else false,
	}
end

local function agents_pane(agents: { any }, focused: any, theme: any)
	local rows = {}
	for _, agent in agents do
		-- Agents come from every listed device; the focused worktree is the
		-- selected device's, and another may use the same workspace id.
		if agent.workspace == focused.id and agent.endpoint == focused.endpoint then
			table.insert(rows, agent_card(agent, theme))
		end
	end
	if #rows == 0 then
		return ui.text { "No agents here", tone = "muted", style = { padding = { x = 8 } } }
	end
	return ui.column {
		grow = true,
		gap = "none",
		section_head("Agents", #rows),
		ui.column {
			grow = true,
			gap = "small",
			scroll = true,
			style = { padding = { y = 2 } },
			table.unpack(rows),
		},
	}
end

return mod {
	subscribe = { "provider/sheprd_details", "provider/material" },
	init = function(previous)
		return previous or {}
	end,

	update = function(state, msg)
		if type(msg) == "table" and msg.tab then state.tab = msg.tab end
	end,

	view = function(state, app)
		local sheprd = app.sheprd or { workspaces = {}, agents = {} }
		local theme = app.sheprd_theme or {}
		local material = app.material
		local focused
		for _, workspace in sheprd.workspaces do
			if workspace.focused then
				focused = workspace
			end
		end
		if not focused then
			return ui.column { class = "sheprd-right", grow = true, padding = "normal", ui.text { "No worktree in focus", tone = "muted" } }
		end
		return ui.column {
			class = "sheprd-right",
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.sidebar },
			ui.row { choice("Files", { tab = "files" }), choice("Git", { tab = "git" }), choice("Agents", { tab = "agents" }) },
			ui.text { focused.label, class = "details-title", size = "large", weight = "bold", truncate = true },
			shared_notice(focused),
			if state.tab == "agents"
				then agents_pane(sheprd.agents or {}, focused, theme)
				else local_pane(state.tab or "git", focused, app.sheprd_details, material),
		}
	end,
}
