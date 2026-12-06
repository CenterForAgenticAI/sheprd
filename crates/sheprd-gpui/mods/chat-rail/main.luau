--!strict
-- The default ACP chat right pane: TODO progress, pull requests, sub-agents,
-- background shells, monitors, tasks, and changed files. Copy this folder into
-- <config>/sheprd/gpui-mods/<your-name>/ to customize it in Luau.
local ui = require("@herdr/ui")

local MAX_ROWS = 24
local AUTO_SHOW_ENDED = 5

local function heading(text)
	return ui.text({ text = text, weight = "bold", tone = "muted", size = "small" })
end

local function is_folded(state, key, auto_fold)
	local override = state.folded[key]
	if override ~= nil then
		return override
	end
	return auto_fold
end

local function section_header(id, key, title, badge_text, badge_tone, subtitle)
	local row = ui.row({
		id = id,
		gap = "small",
		align = "center",
		msg = { toggle_section = key },
		heading(title),
		ui.spacer(),
	})
	if subtitle then
		table.insert(row, ui.text({ text = subtitle, tone = "muted", size = "small", truncate = true }))
	end
	table.insert(row, ui.badge({ text = badge_text, tone = badge_tone }))
	return row
end

local function status_badge(item, running_word)
	if item.state == "running" then
		return ui.badge({ text = running_word, tone = "accent" })
	elseif item.state == "finished" then
		return ui.badge({ text = "done", tone = "success" })
	elseif item.state == "failed" then
		return ui.badge({ text = "failed", tone = "danger" })
	else
		return ui.badge({ text = "stopped", tone = "muted" })
	end
end

local function running_subtext(item)
	local has_elapsed = item.elapsed ~= "" and item.elapsed ~= "0s"
	local has_detail = item.detail ~= nil and item.detail ~= ""
	if has_elapsed and has_detail then
		return item.elapsed .. " · " .. item.detail
	elseif has_detail then
		return item.detail
	elseif has_elapsed then
		return item.elapsed
	end
	return nil
end

local function activity_row(item, icon_name, running_word, read_only)
	local row = ui.row({
		gap = "small",
		align = "center",
		inspect = item.call_id,
		ui.icon({ name = icon_name, tone = "muted" }),
		ui.text({
			text = item.label,
			tone = if item.state == "running" then "normal" else "muted",
			truncate = true,
		}),
		ui.spacer(),
		status_badge(item, running_word),
	})
	if item.state == "running" and item.stoppable and not read_only then
		table.insert(
			row,
			ui.button({
				id = "chat-rail-stop-" .. item.call_id,
				name = "stop",
				tone = "danger",
				stop = item.call_id,
			})
		)
	end
	local sub = if item.state == "running" then running_subtext(item) else nil
	if sub then
		return ui.column({
			gap = "none",
			row,
			ui.text({ text = sub, tone = "muted", size = "small", truncate = true }),
		})
	end
	return row
end

local function plan_section(state, chat)
	local total = #chat.plan
	if total == 0 then
		return nil
	end
	local done = 0
	local active_step = nil
	for _, step in chat.plan do
		if step.status == "completed" then
			done += 1
		elseif step.status == "in_progress" and not active_step then
			active_step = step.content
		end
	end

	local folded = is_folded(state, "plan", false)
	local badge_tone = if done == total then "success" else "muted"
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header(
			"chat-rail-section-3",
			"plan",
			"TODO",
			tostring(done) .. "/" .. tostring(total),
			badge_tone,
			if folded then active_step else nil
		)
	)
	table.insert(section, ui.progress({ value = done / total, tone = "success" }))
	if not folded then
		local body = ui.column({ id = "chat-plan", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local step = chat.plan[i]
			local icon_name = "status-outline-idle"
			local icon_tone = "muted"
			local text_tone = "normal"
			local weight = "normal"
			local strike = false
			if step.status == "completed" then
				icon_name = "status-solid-done"
				icon_tone = "success"
				text_tone = "muted"
				strike = true
			elseif step.status == "in_progress" then
				icon_name = "status-solid-working"
				icon_tone = "warning"
				weight = "bold"
			end
			table.insert(
				body,
				ui.row({
					gap = "small",
					align = "center",
					ui.icon({ name = icon_name, tone = icon_tone }),
					ui.text({
						text = step.content,
						tone = text_tone,
						weight = weight,
						strike = strike,
						truncate = true,
					}),
				})
			)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({ text = "+" .. tostring(total - MAX_ROWS) .. " more", tone = "muted", size = "small" })
			)
		end
		table.insert(section, body)
	end
	return section
end

local function pull_requests_section(state, chat)
	local total = #chat.pull_requests
	if total == 0 then
		return nil
	end
	local folded = is_folded(state, "pull_requests", chat.busy)
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header("chat-rail-section-5", "pull_requests", "PULL REQUESTS", tostring(total), "muted", nil)
	)
	if not folded then
		local body = ui.column({ id = "chat-pull-requests", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local pr = chat.pull_requests[i]
			local tone = pr.tone or "accent"
			table.insert(
				body,
				ui.row({
					id = "chat-rail-pull-request-" .. tostring(i - 1),
					gap = "small",
					align = "center",
					open_url = pr.url,
					ui.icon({ name = "pull-request", tone = tone }),
					ui.text({ text = pr.title, truncate = true }),
					ui.spacer(),
					ui.badge({ text = "#" .. tostring(pr.number), tone = tone }),
				})
			)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({ text = "+" .. tostring(total - MAX_ROWS) .. " more", tone = "muted", size = "small" })
			)
		end
		table.insert(section, body)
	end
	return section
end

local function work_section(state, chat, items, key, section_id, title, icon_name, running_word)
	if #items == 0 then
		return nil
	end
	local running = {}
	local ended = {}
	for _, item in items do
		if item.state == "running" then
			table.insert(running, item)
		else
			table.insert(ended, item)
		end
	end

	local folded = is_folded(state, key, false)
	local badge_text = if #running > 0 then tostring(#running) .. " running" else tostring(#ended) .. " ended"
	local badge_tone = if #running > 0 then "accent" else "muted"
	local section = ui.column({ gap = "small" })
	table.insert(section, section_header(section_id, key, title, badge_text, badge_tone, nil))
	if not folded then
		for _, item in running do
			table.insert(section, activity_row(item, icon_name, running_word, chat.read_only))
		end
		if #ended > 0 then
			local auto_show = #running == 0 and #ended <= AUTO_SHOW_ENDED
			local show_ended = state.ended[key]
			if show_ended == nil then
				show_ended = auto_show
			end
			if #running > 0 or #ended > AUTO_SHOW_ENDED then
				table.insert(
					section,
					ui.row({
						gap = "small",
						align = "center",
						msg = { toggle_ended = key },
						ui.icon({
							name = if show_ended then "chevron-down" else "chevron-right",
							tone = "muted",
						}),
						ui.text({
							text = tostring(#ended) .. " ended",
							tone = "muted",
							size = "small",
						}),
					})
				)
			end
			if show_ended then
				local shown = math.min(#ended, MAX_ROWS)
				for i = 1, shown do
					table.insert(section, activity_row(ended[i], icon_name, running_word, chat.read_only))
				end
				if #ended > MAX_ROWS then
					table.insert(
						section,
						ui.text({
							text = "+" .. tostring(#ended - MAX_ROWS) .. " more",
							tone = "muted",
							size = "small",
						})
					)
				end
			end
		end
	end
	return section
end

local function changed_section(state, chat)
	local total = #chat.changed
	if total == 0 then
		return nil
	end
	local folded = is_folded(state, "changed", chat.busy)
	local section = ui.column({ gap = "small" })
	table.insert(
		section,
		section_header("chat-rail-section-4", "changed", "CHANGED", tostring(total), "muted", nil)
	)
	if not folded then
		local body = ui.column({ id = "chat-changed", gap = "small" })
		local shown = math.min(total, MAX_ROWS)
		for i = 1, shown do
			local file = chat.changed[i]
			local row = ui.row({
				gap = "small",
				align = "center",
				ui.icon({ name = "file", tone = "muted" }),
				ui.text({ text = file.short_path, truncate = true }),
				ui.spacer(),
			})
			if file.added ~= nil then
				table.insert(row, ui.badge({ text = "+" .. tostring(file.added), tone = "success" }))
			end
			if file.removed ~= nil then
				table.insert(row, ui.badge({ text = "−" .. tostring(file.removed), tone = "danger" }))
			end
			table.insert(body, row)
		end
		if total > MAX_ROWS then
			table.insert(
				body,
				ui.text({ text = "+" .. tostring(total - MAX_ROWS) .. " more", tone = "muted", size = "small" })
			)
		end
		table.insert(section, body)
	end
	return section
end

return herdr.mod({
	watch = { "chat" },

	init = function()
		return {
			folded = {},
			ended = {},
		}
	end,

	update = function(state, msg)
		if type(msg) == "table" then
			if type(msg.toggle_section) == "string" then
				local key = msg.toggle_section
				state.folded[key] = not (state.folded[key] == true)
			elseif type(msg.toggle_ended) == "string" then
				local key = msg.toggle_ended
				state.ended[key] = not (state.ended[key] == true)
			end
		end
		return state
	end,

	view = function(state, app)
		local chat = app.chat
		if not chat then
			return nil
		end

		local sections = {}
		local function add(section)
			if section then
				table.insert(sections, section)
			end
		end

		add(plan_section(state, chat))
		add(pull_requests_section(state, chat))
		add(work_section(state, chat, chat.subagents, "subagents", "chat-rail-section-0", "SUB AGENTS", "chevron-right", "working"))
		add(work_section(state, chat, chat.shells, "shells", "chat-rail-section-1", "SHELLS", "terminal", "running"))
		add(work_section(state, chat, chat.monitors, "monitors", "chat-rail-section-2", "MONITORS", "pulse", "watching"))
		add(work_section(state, chat, chat.tasks, "tasks", "chat-rail-section-6", "TASKS", "sparkles", "running"))
		add(changed_section(state, chat))

		if #sections == 0 then
			return nil
		end

		local root = ui.column({ gap = "large" })
		for i, section in sections do
			if i > 1 then
				table.insert(root, ui.divider())
			end
			table.insert(root, section)
		end
		return root
	end,
})
