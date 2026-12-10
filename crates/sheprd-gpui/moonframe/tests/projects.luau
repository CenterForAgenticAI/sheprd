-- The runner loads the bundled modules as locals above this fixture.
local desktop = {
	sidebar_title_height = 32, details_visible = true, moonframe_tools = true,
	workspaces = { { id = "web", endpoint = "local", focused = true, local_folder = "/projects", label = "Web", project_group = "tools" } },
	devices = { { selected = true, project_groups = { { id = "tools", name = "Tools", color = "#998877" } } } },
	agents = {
		{ pane = "agent", workspace = "web", endpoint = "local", name = "Builder", status = "working" },
		{ pane = "agent-2", workspace = "web", endpoint = "local", name = "Antigravity", title = "Improve details panel", activity = "Editing details/main.luau", status = "working", focused = true },
	},
}
table.insert(desktop.workspaces, { id = "linked", endpoint = "local", label = "Feature", linked = true, project_key = "/repo" })
local app = {
	sheprd = desktop,
	sheprd_details = { scope = "/projects", repos = { "/projects/web", "/projects/api" }, directory = "",
		files = { {name = "src", relative = "src", dir = true} },
		git = { path = "/projects/web", branch = "main", changes = { { path = "notes.md", status = "M", counts = {"2","1"} } }, log = { { sha = "abc123", short = "abc123", parents = {}, author = "Ada", subject = "Update notes" } } } },
}
local function has(node, value)
	if type(node) ~= "table" then return false end
	if node.text == value or node.label == value then return true end
	for _, child in ipairs(node) do if has(child, value) then return true end end
	return false
end

local function carries(node, workspace)
    if type(node) ~= "table" then return false end
    if node.carry and node.carry.workspace == workspace then return true end
    for _, child in ipairs(node) do if carries(child, workspace) then return true end end
    return false
end

return mod {
	view = function()
		local grouped = groups.init(nil)
		groups.update(grouped, "toggle")
		local tree = groups.view(grouped, app)
		assert(has(tree, "Tools") and has(tree, "Web"))
		assert(carries(tree, "linked"))
        table.insert(desktop.workspaces, { id = "main", label = "Main", endpoint = "local", project_key = "/repo" })
        local both = groups.view(grouped, app)
        assert(carries(both, "main") and not carries(both, "linked"))
        table.remove(desktop.workspaces)
        local _, sent = groups.update(grouped, { phase = "drop", drop = "tools", carry = { workspace = "web" } })
		assert(sent[1].msg.workspace == "web" and sent[1].msg.id == "tools")
		local pane = details.init(nil)
		assert(has(details.view(pane, app), "notes.md"))
		details.update(pane, {tab = "files"})
		assert(has(details.view(pane, app), "src"))
		details.update(pane, {tab = "agents"})
		local agents_view = details.view(pane, app)
		assert(has(agents_view, "Builder"))
		assert(has(agents_view, "Improve details panel"))
		assert(has(agents_view, "Editing details/main.luau"))
		assert(not has(agents_view, "Antigravity"))
		app.sheprd_details.scope = "/other"
		details.update(pane, {tab = "git"})
		assert(not has(details.view(pane, app), "notes.md"))
		app.sheprd_details.scope = "/projects"
		-- CI on the default branch shows its verdict and the failed check.
		assert(not has(details.view(pane, app), "CI on main"))
		desktop.main_ci = {
			title = "CI on main", summary = "1 failed", tone = "danger", branch = "main",
			headline = "Merge pull request #7", short_oid = "0123456",
			checks = { { name = "lint", tone = "danger", url = "https://github.com/acme/app/actions/runs/1" } },
		}
		local with_ci = details.view(pane, app)
		assert(has(with_ci, "CI on main") and has(with_ci, "1 failed") and has(with_ci, "lint"))
		return ui.row { tree, with_ci }
	end,
}
