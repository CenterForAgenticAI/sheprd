-- Issue Ledger (Concept 20 · Inspired by Linear & GitHub Issues)
-- Inverts the hierarchy: lists real Issue / PR origins first (ws.origin + ws.pr) and shows
-- the focused ticket's autonomous Spec -> Worktree -> Agent -> Diff -> PR progress.

local SHEPRD = "provider:sheprd"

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
		if type(msg) == "table" and msg.active ~= nil then
			state.active = msg.active == true
		end
	end,
	view = function(state, app)
		if not state.active then return ui.column {} end
		local sheprd = app.sheprd or { workspaces = {}, agents = {} }
		local theme = app.sheprd_theme or {}

		local issue_rows = {}
		local other_rows = {}
		for _, ws in sheprd.workspaces or {} do
			local st_raw = ws.agent_status
			local st_label = if st_raw and st_raw ~= "" and st_raw ~= "unknown" then st_raw else nil
			local st_col = (st_label and theme.status and theme.status[st_label]) or theme.muted
			local origin = ws.origin
			local has_ticket = origin ~= nil or ws.pr ~= nil
			local id_tag = if origin and origin.identifier then origin.identifier elseif ws.pr then ws.pr else "WT"
			local title = if origin and origin.title then origin.title else ws.label

			local card = ui.column {
				gap = "none",
				shrink = false,
				cursor = "pointer",
				msg = { focus_workspace = ws.id, endpoint = ws.endpoint },
				to = SHEPRD,
				style = {
					padding = { x = 10, y = 8 },
					radius = 10,
					border = "all",
					border_color = if ws.focused then theme.accent else theme.active,
					background = if ws.focused then theme.active else theme.surface,
				},
				ui.row {
					align = "center",
					gap = "small",
					ui.row { width = 7, height = 7, shrink = false, style = { radius = 4, background = st_col } },
					ui.text { id_tag, size = "small", weight = "bold", style = { color = ws.pr_color or theme.accent } },
					ui.text { ws.repo or "", size = "small", tone = "muted", truncate = true },
					ui.spacer(),
					if st_label then ui.text { st_label, size = "small", style = { color = st_col } } else false,
				},
				ui.text { title, size = "small", weight = "bold", truncate = true, style = { padding = { top = 3 } } },
				ui.row {
					align = "center",
					gap = "small",
					style = { padding = { top = 3 } },
					ui.text { ws.branch or ws.label, size = "small", tone = "muted", truncate = true },
					ui.spacer(),
					if ws.added then ui.text { `{fmt_diff(ws.added, "+")} {fmt_diff(ws.removed or "0", "-")}`, size = "small", tone = "muted" } else false,
				},
			}

			if has_ticket then table.insert(issue_rows, card) else table.insert(other_rows, card) end
		end

		local all_rows = {}
		for _, row in ipairs(issue_rows) do table.insert(all_rows, row) end
		if #other_rows > 0 then
			table.insert(all_rows, ui.text { `UNLINKED WORKTREES ({#other_rows})`, size = "small", weight = "bold", tone = "muted", style = { padding = { top = 8 } } })
			for _, row in ipairs(other_rows) do table.insert(all_rows, row) end
		end

		return ui.column {
			grow = true,
			gap = "small",
			padding = "small",
			style = { background = theme.sidebar, border = "right", border_color = theme.active },
			ui.row {
				align = "center",
				shrink = false,
				ui.text { "ISSUE LEDGER", size = "small", weight = "bold", tone = "muted" },
				ui.spacer(),
				ui.badge { `{#issue_rows} linked` },
			},
			ui.column {
				grow = true,
				scroll = true,
				gap = "small",
				style = { padding = { bottom = 8 } },
				table.unpack(all_rows),
			},
		}
	end,
}
