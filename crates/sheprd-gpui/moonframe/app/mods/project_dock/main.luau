-- Project Dock (Inspired by Finder Columns & Conductor — Merges 07 + 15)
-- Column 1: Projects & Local/Worktrees switch with attention counts
-- Column 2: Clean flat Worktree Deck for ONLY the chosen project (diff, PR, git divergence)

local SHEPRD = "provider:sheprd"

local function fmt_diff(val, prefix: string): string
	local s = tostring(val)
	if string.sub(s, 1, 1) == prefix then return s end
	return prefix .. s
end

local function collect_projects(sheprd)
	local by_proj = {}
	local order = {}
	for _, ws in sheprd.workspaces or {} do
		local name = ws.repo or "Other"
		if not by_proj[name] then
			by_proj[name] = {
				name = name,
				color = ws.repo_tile and ws.repo_tile.background or nil,
				items = {},
				blocked = 0,
				working = 0,
				done = 0,
			}
			table.insert(order, name)
		end
		local p = by_proj[name]
		table.insert(p.items, ws)
		if ws.agent_status == "blocked" then p.blocked += 1
		elseif ws.agent_status == "working" then p.working += 1
		elseif ws.agent_status == "done" then p.done += 1
		end
	end
	return by_proj, order
end

return mod {
	init = function(previous)
		return {
			active = previous and previous.active or false,
			project = previous and previous.project or nil,
			mode = previous and previous.mode or "all", -- "all" | "worktrees" | "local"
		}
	end,

	update = function(state, msg)
		if type(msg) ~= "table" then return end
		if msg.active ~= nil then state.active = msg.active == true
		elseif msg.project then state.project = msg.project
		elseif msg.mode then state.mode = msg.mode
		end
	end,

	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, devices = {} }
		local theme = app.sheprd_theme or {}
		local by_proj, order = collect_projects(sheprd)
		local focused_proj = nil
		for _, ws in sheprd.workspaces or {} do
			if ws.focused and ws.repo and by_proj[ws.repo] then
				focused_proj = ws.repo
				break
			end
		end
		local active_proj = if state.project and by_proj[state.project] then state.project else (focused_proj or order[1])

		local proj_rows = {}
		for _, name in ipairs(order) do
			local p = by_proj[name]
			local sel = name == active_proj
			table.insert(proj_rows, ui.column {
				gap = "none",
				shrink = false,
				cursor = "pointer",
				msg = { project = name },
				style = {
					padding = { x = 9, y = 8 },
					radius = 10,
					border = "all",
					border_color = if sel then theme.accent else theme.active,
					background = if sel then theme.active else theme.surface,
				},
				ui.row {
					align = "center",
					gap = "small",
					if p.color then ui.row { width = 8, height = 8, shrink = false, style = { radius = 2, background = p.color } } else false,
					ui.text { p.name, weight = "bold", truncate = true },
				},
				ui.row {
					gap = "small",
					style = { padding = { top = 4 } },
					ui.text { `{#p.items} wt`, size = "small", tone = "muted" },
					if p.blocked > 0 then ui.text { `{p.blocked} blocked`, size = "small", weight = "bold", style = { color = theme.danger } } else false,
					if p.working > 0 then ui.text { `{p.working} live`, size = "small", weight = "semibold", style = { color = theme.warning } } else false,
					if p.done > 0 then ui.text { `{p.done} done`, size = "small", style = { color = theme.success } } else false,
				},
			})
		end

		local wt_rows = {}
		local chosen = active_proj and by_proj[active_proj]
		if chosen then
			for _, ws in ipairs(chosen.items) do
				local keep = state.mode == "all"
					or (state.mode == "worktrees" and ws.linked == true)
					or (state.mode == "local" and not ws.linked)
				if keep then
					local st_col = (theme.status and theme.status[ws.agent_status]) or theme.muted
					table.insert(wt_rows, ui.column {
						gap = "none",
						shrink = false,
						cursor = "pointer",
						msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
						to = SHEPRD,
						context = { menu = "workspace", workspace = ws.id, endpoint = ws.endpoint },
						style = {
							padding = { x = 10, y = 8 },
							radius = 10,
							border = "all",
							border_color = if ws.focused then theme.accent elseif ws.agent_status == "blocked" then theme.danger else theme.active,
							background = if ws.focused then theme.active else theme.surface,
						},
						ui.row {
							align = "center",
							gap = "small",
							ui.row { width = 7, height = 7, shrink = false, style = { radius = 4, background = st_col } },
							ui.row { grow = true, ui.text { ws.label, weight = "bold", truncate = true } },
							if ws.pr then ui.text { ws.pr, size = "small", weight = "semibold", style = { color = ws.pr_color or theme.success } } else false,
						},
						ui.row {
							align = "center",
							gap = "small",
							style = { padding = { top = 3 } },
							ui.text { ws.branch or (if ws.linked then "worktree" else "main checkout"), size = "small", tone = "muted", truncate = true },
							ui.spacer(),
							if ws.added then ui.text { fmt_diff(ws.added, "+"), size = "small", style = { color = theme.added or theme.success } } else false,
							if ws.removed then ui.text { fmt_diff(ws.removed, "-"), size = "small", style = { color = theme.removed or theme.danger } } else false,
						},
					})
				end
			end
		end

		local function mode_btn(id, label)
			local on = state.mode == id
			return ui.row {
				grow = true,
				justify = "center",
				cursor = "pointer",
				msg = { mode = id },
				style = { padding = { x = 6, y = 4 }, radius = 7, background = if on then theme.surface else nil },
				ui.text { label, size = "small", weight = if on then "bold" else nil, tone = if on then nil else "muted" },
			}
		end

		return ui.hsplit {
			id = "project-dock-cols",
			-- Col 1: Projects (resizable!)
			ui.pane {
				size = 170,
				min = 120,
				fixed = true,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.text { "PROJECTS", size = "small", weight = "bold", tone = "muted" },
					ui.column { grow = true, scroll = true, gap = "small", style = { padding = { bottom = 8 } }, table.unpack(proj_rows) },
					ui.row {
						cursor = "pointer",
						msg = { command = "new_worktree" },
						to = SHEPRD,
						justify = "center",
						style = { padding = { x = 6, y = 5 }, radius = 8, background = theme.accent },
						ui.text { "+ New Worktree", size = "small", weight = "bold", style = { color = theme.on_accent } },
					},
				},
			},
			-- Col 2: Flat Worktree Deck for chosen project (grows smoothly as you resize!)
			ui.pane {
				min = 180,
				ui.column {
					grow = true,
					gap = "small",
					padding = "small",
					style = { background = theme.sidebar },
					ui.row {
						align = "center",
						ui.text { active_proj or "Worktrees", weight = "bold", truncate = true },
						ui.spacer(),
						ui.text { `{#wt_rows}`, size = "small", tone = "muted" },
					},
					ui.row {
						gap = "none",
						style = { padding = { x = 2, y = 2 }, radius = 9, background = theme.active },
						mode_btn("all", "All"),
						mode_btn("worktrees", "Worktrees"),
						mode_btn("local", "Local"),
					},
					ui.column { grow = true, scroll = true, gap = "small", table.unpack(wt_rows) },
				},
			},
		}
	end,
}
