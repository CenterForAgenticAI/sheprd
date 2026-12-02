-- Sheprd's GitHub Issues list, in Luau: recent issues across checked-out
-- repositories and the signed-in account, most recent first, filtered and
-- sorted by the same Swift model as `IssuesList`.
--
-- It reads `app.issues` (ios/SheprdRemote/Luau/IssuesProvider.swift) and asks
-- `provider:issues` for search, sort, refresh, filter reset, and actions.
local row = use "row"

type State = {}

local function header(title: string, shown: number, total: number)
	return ui.row {
		ui.text { title },
		ui.spacer {},
		total > shown and ui.text { shown .. " of " .. total, digits = true } or false,
	}
end

local function dot(issue): string
	if not issue then
		return "secondary"
	elseif issue.state == "open" then
		return "green"
	end
	return "teal"
end

local function section(title: string, keys, total: number, issues)
	if #keys == 0 then
		return false
	end
	local dots = {}
	for i, id in keys do
		dots[i] = dot(issues[id])
	end
	return ui.section {
		key = "items",
		header = header(title, #keys, total),
		count = #keys,
		row = function(i)
			local issue = issues[keys[i]]
			if not issue then
				return ui.text { "" }
			end
			return row.view(issue)
		end,
		edge = { letter = string.upper(string.sub(title, 1, 1)), dots = dots },
	}
end

local function loading()
	return ui.row {
		gap = 8,
		ui.spacer {},
		ui.progress {},
		ui.text { "Loading issues…", style = { color = "secondary" } },
		ui.spacer {},
	}
end

local function empty(issues)
	if issues.status == "noAccount" then
		return ui.unavailable {
			"No GitHub account",
			icon = "smallcircle.filled.circle",
			description = "Sign in to GitHub on this "
				.. issues.device
				.. ", or let a paired computer lend its sign-in.",
			ui.button { "Open Settings › GitHub", variant = "primary", msg = "github" },
		}
	elseif issues.loading and #issues.items == 0 then
		return loading()
	elseif issues.status == "unread" then
		return loading()
	elseif issues.status == "failed" and not issues.any then
		return ui.unavailable {
			"GitHub could not be read",
			icon = "exclamationmark.triangle",
			description = "Pull down to try again.",
		}
	elseif issues.any and #issues.items == 0 and issues.query ~= "" then
		return ui.unavailable { variant = "search", query = issues.query }
	elseif #issues.items == 0 and (issues.any or issues.filtered) then
		return ui.unavailable {
			"No issues",
			icon = "line.3.horizontal.decrease.circle",
			description = "None match the filter.",
			ui.button { "Show Open Issues", msg = "resetFilter" },
		}
	elseif issues.status == "read" and not issues.any then
		return ui.unavailable {
			"No open issues",
			icon = "smallcircle.filled.circle",
			description = "Recent open issues across your repositories, and issues you created or are assigned to, appear here.",
		}
	end
	return nil
end

local INDEXED_FROM = 12

return mod {
	init = function(previous)
		return previous or {}
	end,

	update = function(state: State, msg)
		if msg == "refresh" then
			return state, { { to = "provider:issues", msg = { refresh = true } } }
		elseif msg == "github" then
			return state, { { to = "provider:issues", msg = { github = true } } }
		elseif msg == "resetFilter" then
			return state, { { to = "provider:issues", msg = { resetFilter = true } } }
		elseif type(msg) == "table" and msg.msg == "query" then
			return state, { { to = "provider:issues", msg = { query = msg.value } } }
		elseif type(msg) == "table" and msg.msg == "sort" then
			return state, { { to = "provider:issues", msg = { sort = msg.value } } }
		elseif type(msg) == "table" and ((msg.device and msg.workspace) or msg.web or msg.worktree) then
			return state, { { to = "provider:issues", msg = msg } }
		end
		return state
	end,

	view = function(state: State, app)
		local given = app.issues or {}
		local issues = {
			status = given.status or "unread",
			loading = given.loading or false,
			refreshing = given.refreshing or false,
			query = given.query or "",
			sort = given.sort or "updated",
			filtered = given.filtered or false,
			sectionTitle = given.sectionTitle or "Recent",
			device = given.device or "iPhone",
			any = given.any or false,
			items = given.items or {},
			total = given.total or 0,
			rows = given.rows or {},
		}
		local list = {
			variant = "inset",
			edge = #issues.items >= INDEXED_FROM,
			titleMode = "inline",
			refresh = "refresh",
			refreshing = issues.refreshing,
			search = {
				value = issues.query,
				change = "query",
				prompt = "Title, repository, author, label",
				placement = "always",
			},
			toolbar = {
				ui.menu {
					icon = "arrow.up.arrow.down",
					place = "leading",
					ui.picker {
						"Sort Issues",
						value = issues.sort,
						change = "sort",
						options = {
							{ value = "updated", label = "Recently Updated", icon = "clock" },
							{ value = "comments", label = "Most Discussed", icon = "bubble.left.and.bubble.right" },
						},
					},
				},
			},
		}
		local overlay = empty(issues)
		if overlay then
			list.overlay = { place = "center", overlay }
		end
		if issues.status == "failed" and issues.any then
			table.insert(
				list,
				ui.section {
					key = "failed",
					ui.label {
						"GitHub could not be read. These may be out of date.",
						icon = "exclamationmark.triangle",
						style = { font = "footnote", color = "secondary" },
					},
				}
			)
		end
		table.insert(list, section(issues.sectionTitle, issues.items, issues.total, issues.rows))
		return ui.list(list)
	end,
}
