-- Exercises the 12 deduplicated Moonframe layouts, the top-right live Layout Switcher,
-- Customize visibility toggles, and the Agent View (T3-inspired) active/settled workflow.

local sample_app = {
	sheprd_theme = {
		accent = "#6855e0", on_accent = "#ffffff", active = "#e3e0ea",
		background = "#ffffff", sidebar = "#f4f3f6", surface = "#ffffff",
		foreground = "#1a1921", subtext = "#5b5868", muted = "#8c889b",
		danger = "#dc3545", success = "#0d9488", warning = "#c98a00",
		added = "#1f9d63", removed = "#dc3545", unread = "#2563eb",
		status = { blocked = "#dc3545", working = "#c98a00", done = "#0d9488", idle = "#1f9d63" },
	},
	sheprd = {
		sidebar_visible = true,
		agents_list = true,
		moonframe_tools = true,
		moonframe_layouts = true,
		details_visible = false,
		devices = {
			{
				id = "local", label = "Local", selected = true, connected = true,
				workspaces = {
					{
						id = "ws1", endpoint = "local", label = "#1869 dim sessions", repo = "herdr-gpui",
						branch = "feat/sidebar-dim-sessions", linked = true, focused = true,
						agent_status = "blocked", pr = "#1869", pr_color = "#1f9d63",
						added = "142", removed = "38",
						origin = { kind = "github", identifier = "#1869", title = "Dim untouched sidebar sessions" },
						repo_tile = { letters = "HG", background = "#6855e0", foreground = "#ffffff" },
					},
					{
						id = "ws2", endpoint = "local", label = "#1742 web shares", repo = "herdr-gpui",
						branch = "feat/web-shares", linked = true, focused = false,
						agent_status = "done", pr = "#1742", pr_color = "#1f9d63",
						added = "620", removed = "185",
						repo_tile = { letters = "HG", background = "#6855e0", foreground = "#ffffff" },
					},
				},
			},
		},
		workspaces = {
			{
				id = "ws1", endpoint = "local", label = "#1869 dim sessions", repo = "herdr-gpui",
				branch = "feat/sidebar-dim-sessions", linked = true, focused = true,
				agent_status = "blocked", pr = "#1869", pr_color = "#1f9d63",
				added = "142", removed = "38",
				origin = { kind = "github", identifier = "#1869", title = "Dim untouched sidebar sessions" },
				repo_tile = { letters = "HG", background = "#6855e0", foreground = "#ffffff" },
			},
			{
				id = "ws2", endpoint = "local", label = "#1742 web shares", repo = "herdr-gpui",
				branch = "feat/web-shares", linked = true, focused = false,
				agent_status = "done", pr = "#1742", pr_color = "#1f9d63",
				added = "620", removed = "185",
				repo_tile = { letters = "HG", background = "#6855e0", foreground = "#ffffff" },
			},
		},
		agents = {
			{ pane = "p1", workspace = "ws1", workspace_label = "#1869 dim sessions", endpoint = "local", host = "Local", name = "Antigravity", status = "blocked", title = "Dim untouched sessions", unread = true, focused = true },
			{ pane = "p2", workspace = "ws2", workspace_label = "#1742 web shares", endpoint = "local", host = "Local", name = "Claude", status = "done", title = "Encrypted web shares", unread = true, focused = false },
			{ pane = "p3", workspace = "ws2", workspace_label = "green-cloud", endpoint = "local", host = "Local", name = "Codex", status = "working", state = "working 4m", title = "Sub-agent fan-out", unread = false, focused = false },
			{ pane = "p4", workspace = "ws2", workspace_label = "brave-valley", endpoint = "local", host = "Local", name = "Gemini", status = "idle", title = "Desktop UX layouts", unread = false, focused = false },
		},
	},
}

local function has_text(node, needle)
	if type(node) ~= "table" then return false end
	if node.text == needle or node[1] == needle then return true end
	if node.content and has_text(node.content, needle) then return true end
	for _, child in ipairs(node) do
		if has_text(child, needle) then return true end
	end
	return false
end

return mod {
	view = function()
		-- Verify main shell switches across all 12 layouts and customizes enabled visibility
		local st = shell.init(nil)
		assert(st.window_layout == "classic")
		-- An Agent View saved before anyone picked one opens as Classic; a picked one stays.
		assert(shell.init({ window_layout = "settled_stream" }).window_layout == "classic")
		shell.update(st, { set_window_layout = "settled_stream" })
		assert(shell.init(st).window_layout == "settled_stream")
		shell.update(st, { toggle_layout_menu = true })
		local pop = shell.view(st, sample_app)
		assert(has_text(pop, "Window Layout"))
		assert(has_text(pop, "Agent View"))

		shell.update(st, { toggle_layout_customize = true })
		shell.update(st, { preset_layouts = "top3" })
		assert(st.enabled_layouts.classic and st.enabled_layouts.three_pane and st.enabled_layouts.settled_stream)
		assert(not st.enabled_layouts.swarm_radar)
		shell.update(st, { preset_layouts = "all" })

		local ids = { "classic", "three_pane", "settled_stream", "project_dock", "pipeline", "war_room", "fleet_table", "chrono_river", "spaces_peek", "issue_ledger", "agent_arena", "swarm_radar" }
		for _, id in ipairs(ids) do
			shell.update(st, { set_window_layout = id })
			local tree = shell.view(st, sample_app)
			assert(type(tree) == "table", `layout {id} failed to render`)
		end

		-- The switcher ends the header's top row: after the title bar end when
		-- the tabs are that row, else floating over the window's top right.
		local function trigger(node)
			if type(node) ~= "table" then return nil end
			if node.class == "mf-layout-trigger" then return node end
			for _, child in ipairs(node) do
				local found = trigger(child)
				if found then return found end
			end
			return nil
		end
		local classic = shell.init(nil)
		shell.update(classic, { set_window_layout = "classic" })
		local _, actions = shell.update(classic, { measured = "switcher", width = 90 })
		assert(classic.header_room == 90, "the title bar is told the switcher's width")
		assert(actions and actions[#actions].msg.header_trailing == 90)
		for _, full in ipairs({ false, true }) do
			classic.full_header = full
			for _, width in ipairs({ 324, 260, 0 }) do
				classic.left = width
				local tree = shell.view(classic, sample_app)
				local button = assert(trigger(tree), "the switcher must remain accessible")
				assert(has_text(button, "Classic"), "the switcher keeps its name")
				local floats = false
				for _, child in ipairs(tree) do
					if type(child) == "table" and child.float and trigger(child) then floats = true end
				end
				assert(floats == full, "one header row places it after the title bar end")
			end
		end
		shell.update(classic, { set_window_layout = "settled_stream" })
		classic.full_header = false
		local _, released = shell.update(classic, {})
		assert(classic.header_room == 0, "other layouts keep the tab strip's room")

		-- Verify user-created custom layouts appear in the select, render cleanly, and can be created/deleted
		sample_app.sheprd_layouts = {
			dir = "~/.config/sheprd/layouts",
			user_mods = { "custom_panel" },
			created_seq = 1,
			last_created = "custom:deep-review",
			errors = {},
			layouts = {
				{
					id = "custom:deep-review",
					slug = "deep-review",
					name = "Deep Review",
					origin = "Custom · Top pipeline + settled agents",
					icon = "sparkles",
					custom = true,
					left = { mod = "settled_agents", width = 344 },
					top = { mod = "pipeline", height = 220 },
					right = { mod = "details", width = 280 },
					show_activity_bar = true,
					show_status_bar = true,
				},
			},
		}
		shell.update(st, { toggle_layout_menu = true })
		local pop_custom = shell.view(st, sample_app)
		assert(has_text(pop_custom, "CUSTOM LAYOUTS"))
		assert(has_text(pop_custom, "Deep Review"))
		assert(has_text(pop_custom, "+ New"))

		-- Exercise the in-app `+ New` layout creator flow
		shell.update(st, { open_new_layout = true })
		local creator_view = shell.view(st, sample_app)
		assert(has_text(creator_view, "New Custom Layout"))
		assert(has_text(creator_view, "Create & Switch"))
		shell.update(st, { set_draft_name = true, value = "Ops Command" })
		shell.update(st, { set_draft_left = "war_room" })
		shell.update(st, { set_draft_top = "fleet_table" })
		local _, create_fx = shell.update(st, { submit_new_layout = true })
		assert(create_fx and create_fx[1].to == "provider:sheprd_layouts")
		assert(create_fx[1].msg.create.name == "Ops Command")
		assert(create_fx[1].msg.create.left_mod == "war_room")
		assert(create_fx[1].msg.create.top_mod == "fleet_table")

		-- Exercise live Cmd-drag pane swap & re-split and saving the rearranged tree
		shell.update(st, { set_window_layout = "settled_stream" })
		shell.update(st, {
			action = "pane_drop",
			layout_id = "settled_stream",
			phase = "drop",
			target = "body",
			carry = { scope = "sheprd-window", pane = "settled_agents" },
			x = 0.5,
			y = 0.5,
		})
		assert(st.trees and st.trees.settled_stream, "expected rearranged split-tree after pane_drop")
		assert(st.trees.settled_stream.a.id == "body" and st.trees.settled_stream.b.id == "settled_agents")
		shell.update(st, { open_save_arrangement = true, root = st.trees.settled_stream })
		shell.update(st, { set_draft_name = true, value = "Swapped Stream" })
		local _, tree_fx = shell.update(st, { submit_new_layout = true })
		assert(tree_fx and tree_fx[1].to == "provider:sheprd_layouts")
		assert(tree_fx[1].msg.create.tree and tree_fx[1].msg.create.tree.a.id == "body")

		-- Exercise custom layout deletion
		local _, del_fx = shell.update(st, { delete_custom_layout = "deep-review", id = "custom:deep-review" })
		assert(del_fx and del_fx[1].to == "provider:sheprd_layouts" and del_fx[1].msg.delete == "deep-review")

		-- Verify Agent View settle/wake behavior
		local ss = settled.init(nil)
		local v1 = settled.view(ss, sample_app)
		assert(has_text(v1, "Dim untouched sessions"))
		assert(not has_text(v1, "Settled"), "nothing is settled yet")
		settled.update(ss, { settle = "local/p2" })
		local v2 = settled.view(ss, sample_app)
		assert(has_text(v2, "Settled"))
		assert(has_text(v2, "Encrypted web shares"))
		local _, sent = settled.update(ss, { focus_and_wake = { key = "local/p2", pane = "p2", endpoint = "local" } })
		assert(not ss.settled["local/p2"])
		assert(sent and sent[1].msg.focus_pane == "p2")

		return v2
	end,
}
