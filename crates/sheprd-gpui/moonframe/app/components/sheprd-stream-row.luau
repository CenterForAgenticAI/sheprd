-- One agent of the Agent View: space and pull request, title, latest
-- reply or question, then host and status. Its data is `agent.row`, which
-- the agent's own daemon sends phones too; the words here are the phones'
-- (`ChatStatusLine.swift`, `ChatRowStatus.kt`): change them together.

type PullRequest = { number: number, tone: string, color: string }

-- `app.sheprd.agents[i].row`; see docs/moonframe.md.
type Row = {
	title: string,
	title_code: { any }?,
	preview: string?,
	code: { any }?,
	summary: string?,
	place: string?,
	computer: string?,
	terminal: boolean?,
	state: string,
	finished: boolean?,
	running: number?,
	failure: string?,
	clock: string?,
	time: string?,
	pr: PullRequest?,
	unopened: boolean?,
	labels: { string }?,
}

type Props = {
	row: Row,
	unread: boolean?,
	drafted: boolean?,
	selected: boolean?,
	-- Listed under its worktree's heading, which names it.
	grouped: boolean?,
	hide_host: boolean?,
	title_lines: number?,
	preview_lines: number?,
	-- "single", "first", "middle" or "last" in its section's card.
	pos: string?,
	theme: any,
}

-- Pinned text sizes and line height, so the list's row heights (the mod's
-- `row_height`) hold whatever the app's base font.
local TITLE = 14
local PREVIEW = 13
local TEXT = 12
local LINE = 1.3
local RADIUS = 12

-- Where an agent stands: its mark, words, color, and whether the words
-- tell the time.
local function status_line(row: Row, theme: any): (string, string, string?)
	local colors = theme.status or {}
	local blocked = colors.blocked or theme.danger
	local working = colors.working or theme.warning
	local done = colors.done or theme.success
	local clock = row.clock
	if row.state == "working" then
		return "working", if clock then `Working · {clock}` else "Working", working
	elseif row.state == "asking" then
		return "dot", "Question · needs an answer", blocked
	elseif row.state == "sign_in" then
		return "dot", "Sign in to continue", blocked
	elseif row.state == "failed" then
		return "failed", if row.failure then `Failed · {row.failure}` else "Failed", blocked
	elseif row.state == "starting" then
		return "starting", "Starting…", nil
	elseif row.state ~= "idle" then
		return "dot", "Needs you", blocked
	end
	local finished = row.finished == true
	local words = if finished then "Finished" else "Idle"
	local color = if finished then done else nil
	if (row.running or 0) > 0 then
		return if finished then "dot" else "background", `{words} · {row.running} still running`, color
	end
	if clock then words = if finished then `Finished {clock}` else `Idle · {clock}` end
	return if finished then "dot" else "ring", words, color
end

local ICONS = { failed = "app-status-failed", background = "app-status-background", starting = "app-status-starting" }

local function status_mark(mark: string, color: string?, theme: any)
	if mark == "working" then
		return ui.icon { "app-status-orbit", spin = true, size = TEXT, style = { color = color } }
	elseif ICONS[mark] then
		return ui.icon { ICONS[mark], size = TEXT, style = { color = color or theme.muted } }
	end
	return ui.row {
		width = 8,
		height = 8,
		shrink = false,
		style = {
			radius = 4,
			background = if mark == "dot" then color else nil,
			border = if mark == "dot" then nil else "all",
			border_color = if mark == "dot" then nil else theme.muted,
		},
	}
end

-- The unread rail: the status that wants attention, else finished.
local function rail_color(row: Row, theme: any): string?
	local colors = theme.status or {}
	if row.state == "working" then return colors.working or theme.warning end
	if row.state == "idle" or row.state == "starting" then return colors.done or theme.success end
	return colors.blocked or theme.danger
end

local PR_ICONS = {
	attention = "circle-x",
	held = "triangle-alert",
	merged = "git-merge",
	queued = "hourglass",
	ready = "circle-check",
	waiting = "clock",
}

-- The phones' cards stand out from the list behind them. A theme's surface
-- is often the sidebar's own color; its background then is not.
local function card_color(theme: any): string?
	if theme.surface ~= theme.sidebar then return theme.surface end
	return theme.background or theme.surface
end

local function pill(text: string, color: string?, icon: string?)
	return ui.row {
		shrink = false,
		align = "center",
		style = { gap = 3, padding = { x = 6, y = 0 }, radius = 8, background = if color and #color == 7 then `{color}22` else nil },
		if icon then ui.icon { icon, size = TEXT - 1, style = { color = color } } else false,
		ui.text { text, size = TEXT, weight = "semibold", style = { color = color } },
	}
end

return component {
	title = "Sheprd Stream Row",
	category = "Sheprd",
	icon = "message-square-text",
	description = "An agent in the Agent View: space and pull request, title and preview, and the host with the agent's status in the phones' words.",
	when = "In the Agent View's list, inside the clickable row.",
	props = {
		["row"] = "the agent's `row`, as its daemon tells phones",
		["unread"] = "whether it has news the person has not read: a rail, and a bolder title",
		["drafted"] = "whether its chat holds a draft not sent",
		["selected"] = "whether it is the agent shown",
		["grouped"] = "whether a heading above already names its worktree",
		["hide_host"] = "whether hosts are hidden",
		["title_lines"] = "how many lines the title takes (2)",
		["preview_lines"] = "how many lines the preview takes (3)",
		["pos"] = "its place in the section's card: \"single\", \"first\", \"middle\" or \"last\"",
		["theme"] = "`app.sheprd_theme`",
	},
	example = {
		row = {
			title = "Direct connections on the same network",
			preview = "Should I go ahead with the separate LocalRoute type, or extend Route?",
			code = { { 38, 47 } },
			place = "direct lan routes",
			computer = "studio",
			state = "asking",
			time = "2m",
			pr = { number = 697, tone = "ready", color = "#1a7f37" },
		},
		unread = true,
		theme = { status = { blocked = "#dc3545" } },
	},

	build = function(props: Props)
		local theme = props.theme or {}
		local row = props.row
		local unread = props.unread == true
		local selected = props.selected == true
		local background = card_color(theme)
		if selected then
			-- The list item underneath is opaque in the sidebar color.
			background = if theme.accent and #theme.accent == 7 then `{theme.accent}14` else theme.active
		end
		local pos = props.pos or "single"
		local first = pos == "single" or pos == "first"
		local last = pos == "single" or pos == "last"
		local top, bottom = if first then RADIUS else 0, if last then RADIUS else 0
		local mark, words, color = status_line(row, theme)
		local has_preview = type(row.preview) == "string" and row.preview ~= ""
		local place = if props.grouped then nil else row.place
		local host = if props.hide_host or row.computer == "" then nil else row.computer
		local pr = row.pr
		local place_color = if selected then theme.foreground elseif pr and pr.tone == "merged" then pr.color else theme.muted
		local badge: any = false
		if pr then
			badge = pill(`#{pr.number}`, pr.color, PR_ICONS[pr.tone] or "pencil")
		elseif row.unopened then
			badge = pill("+PR", theme.warning, nil)
		end
		local time = if row.time then ui.text {
			row.time,
			size = TEXT,
			weight = if unread then "semibold" else "normal",
			style = { color = if unread then theme.accent else theme.muted },
		} else false
		local standing: any
		if not row.terminal then
			standing = ui.row {
				class = "mf-stream-status",
				shrink = true,
				align = "center",
				style = { gap = 4 },
				status_mark(mark, color, theme),
				ui.text { words, size = TEXT, weight = "medium", truncate = true, tone = if color then nil else "muted", style = if color then { color = color } else nil },
			}
		elseif row.state == "idle" then
			standing = time
		else
			-- A terminal's agent has the word alone, as its pane tells no more.
			standing = ui.text { if row.state == "working" then "Working" else "Needs you", size = TEXT, style = { color = color } }
		end
		local labels = {}
		for _, label in row.labels or {} do
			table.insert(labels, ui.row { shrink = false, style = { padding = { x = 6, y = 0 }, radius = 8, background = theme.active }, ui.text { label, size = TEXT, weight = "semibold", tone = "muted" } })
		end
		return ui.row {
			grow = true,
			-- Keep the selection tint under the pointer.
			class = if selected then "mf-stream-selected" else "mf-stream-row",
			align = "stretch",
			gap = "none",
			style = {
				margin = { x = 8, bottom = if last then 6 else 0 },
				radius = { top, top, bottom, bottom },
				background = background,
			},
			-- The rail keeps its room when read, so titles align.
			ui.row { width = 3, shrink = false, style = { radius = 2, margin = { left = 4, y = 10 }, background = if unread then rail_color(row, theme) else nil } },
			ui.row {
				grow = true,
				align = "center",
				style = {
					gap = 8,
					margin = { left = 7 },
					padding = { right = 8, y = 9 },
					line_height = LINE,
					border = if last then nil else "bottom",
					border_color = theme.active,
				},
				ui.column {
					grow = true,
					style = { gap = 3 },
					if place then ui.row {
						align = "center",
						height = 19,
						style = { gap = 5 },
						ui.icon { "layers", size = TITLE, style = { color = if selected then theme.accent else theme.muted } },
						ui.row {
							grow = true,
							shrink = true,
							ui.text {
								place,
								size = if selected then TITLE else TEXT,
								weight = if selected then "bold" else "semibold",
								truncate = true,
								style = { color = place_color },
							},
						},
						badge,
					} else false,
					ui.row {
						align = "start",
						gap = "small",
						ui.row { grow = true, ui.text { row.title, size = TITLE, lines = props.title_lines or 2, weight = if unread then "semibold" elseif selected then "medium" else "normal", marks = row.title_code } },
						if props.drafted then ui.icon { name = "pencil", size = "small", tooltip = "Draft not sent", style = { color = theme.accent } } else false,
						if row.terminal then false else time,
					},
					if has_preview then ui.row {
						align = "start",
						style = { gap = 4 },
						if row.terminal then ui.icon { "terminal", size = PREVIEW, tone = "muted" }
							elseif row.summary == "summary" then ui.icon { "sparkles", size = PREVIEW, tone = "muted" }
							elseif row.summary == "no_summary" then ui.icon { "triangle-alert", size = PREVIEW, tone = "muted" }
							else false,
						ui.row {
							grow = true,
							ui.text {
								row.preview,
								size = PREVIEW,
								tone = if unread or selected then nil else "muted",
								style = if selected then { color = theme.subtext } else nil,
								lines = props.preview_lines or 3,
								marks = row.code,
							},
						},
					} else false,
					if not place and badge then ui.row { justify = "end", badge } else false,
					ui.row {
						align = "center",
						justify = "between",
						gap = "small",
						if host then ui.row {
							class = "mf-stream-host",
							align = "center",
							shrink = true,
							style = { gap = 4 },
							ui.icon { "server", size = TEXT, style = { color = if selected then theme.subtext else theme.muted } },
							ui.text {
								host,
								size = TEXT,
								weight = if selected then "medium" else "semibold",
								tone = if selected then nil else "muted",
								style = if selected then { color = theme.subtext } else nil,
								truncate = true,
							},
						} else ui.row {},
						standing,
					},
					if #labels > 0 then ui.row { gap = "small", style = { clip = true }, table.unpack(labels) } else false,
				},
				ui.icon { "chevron-right", size = TEXT, tone = if selected then nil else "muted", style = if selected then { color = theme.accent } else { opacity = 0.5 } },
			},
		}
	end,
}
