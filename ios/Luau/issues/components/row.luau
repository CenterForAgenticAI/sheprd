-- An issue's row: repository and number, title, labels & comment count, and
-- whether a paired computer holds a worktree or checkout of its repo.
-- Tapping opens the issue detail screen; its menu creates a worktree, opens
-- an active workspace, or opens the issue on GitHub.
local row = {}

local looks = {
	open = { symbol = "smallcircle.filled.circle", label = "Open", color = "green" },
	closedCompleted = { symbol = "checkmark.circle", label = "Closed", color = "purple" },
	closedNotPlanned = { symbol = "slash.circle", label = "Not planned", color = "secondary" },
	unknown = { symbol = "smallcircle.filled.circle", label = "Issue", color = "secondary" },
}

local function iconText(text: string, icon: string, style)
	return ui.row {
		gap = 4,
		ui.icon { icon, style = style },
		ui.text { text, lines = 1, style = style },
	}
end

local function labelPill(label)
	local fg = label.color and ("#" .. label.color) or "secondary"
	local bg = label.color and ("#" .. label.color .. "/16") or "fill"
	return ui.text {
		label.name,
		lines = 1,
		padding = { 2, 7 },
		style = { font = "caption2", weight = "semibold", color = fg, background = bg, radius = 99 },
	}
end

local function metaLine(issue)
	local labels = issue.labels or {}
	local comments = issue.comments or 0
	if #labels == 0 and comments == 0 then
		return false
	end
	local items = { gap = 6 }
	for i = 1, math.min(#labels, 3) do
		table.insert(items, labelPill(labels[i]))
	end
	table.insert(items, ui.spacer {})
	if comments > 0 then
		table.insert(items, ui.row {
			gap = 4,
			ui.icon { "bubble.left", style = { font = "caption", color = "secondary" } },
			ui.text { tostring(comments), digits = true, style = { font = "caption", color = "secondary" } },
		})
	end
	return ui.row(items)
end

local function whereLine(issue)
	local first = issue.places and issue.places[1]
	if first then
		local others = (issue.computers or 1) - 1
		local text = others == 0 and "Worktree on " .. first.computer
			or "Worktree on " .. first.computer .. " and " .. others .. " more"
		return iconText(text, "laptopcomputer", { font = "caption2", color = "secondary" })
	end
	local repos = issue.repoComputers or {}
	if #repos > 0 then
		local names = #repos == 1 and repos[1] or (repos[1] .. ", " .. repos[2])
		local suffix = #repos > 2 and (" +" .. (#repos - 2)) or ""
		return iconText("Repo on " .. names .. suffix, "arrow.triangle.branch", { font = "caption2", color = "accent" })
	end
	return iconText("No checkout on any computer", "icloud", { font = "caption2", color = "tertiary" })
end

local function menu(issue)
	local items = {
		ui.button {
			"Create Worktree",
			icon = "arrow.triangle.branch",
			msg = { worktree = issue.id },
		},
	}
	for _, place in issue.places or {} do
		table.insert(items, ui.button {
			"Open Workspace on " .. place.computer,
			icon = "laptopcomputer",
			msg = { device = place.device, workspace = place.workspace },
		})
	end
	if issue.url then
		table.insert(items, ui.button { "Open on GitHub", icon = "safari", msg = { web = issue.id } })
		table.insert(items, ui.share { url = issue.url })
	end
	return items
end

function row.view(issue)
	local look = looks[issue.state] or looks.unknown
	return ui.link {
		route = { issue = issue.id },
		context = menu(issue),
		ui.column {
			gap = 5,
			padding = { 2, 0 },
			ui.row {
				gap = 6,
				ui.icon { look.symbol, style = { font = "caption", weight = "semibold", color = look.color } },
				ui.text { issue.repository, lines = 1, style = { font = "caption", design = "monospaced", color = "secondary" } },
				ui.spacer {},
				ui.text { issue.age, style = { font = "caption", color = "secondary" } },
			},
			ui.text { issue.title, lines = 2 },
			metaLine(issue),
			whereLine(issue),
		},
	}
end

return row
