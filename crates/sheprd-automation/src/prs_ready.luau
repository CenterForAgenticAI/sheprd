--!strict
-- The "Get PRs ready" panel in a chat's right sidebar, drawn by `sheprd chat rail
-- prs-ready` so every agent shows the same one. The chat program calls this
-- with where each pull request stands, again whenever that changes, and shows
-- the panel it returns. It gets facts and returns a table: nothing else.

type Checks = { total: number, failed: number, pending: number, complete: boolean }
type Pull = {
	url: string,
	name: string, -- OWNER/REPO#N
	number: number,
	state: "open" | "merged" | "closed",
	error: string?, -- why GitHub could not be asked
	checks: Checks?, -- nil until GitHub answered once
	conflicting: boolean,
	decision: string?, -- GitHub's reviewDecision
	changes_requested: boolean, -- by GitHub's decision or any one reviewer
	unresolved: number, -- review conversations nobody resolved
	score: number?, -- a review bot's confidence, of 5
}
type Facts = { state: "on" | "done" | "stopped", pulls: { Pull } }

local BADGES = {
	on = { text = "On", tone = "accent" },
	done = { text = "Done", tone = "success" },
	stopped = { text = "Stopped", tone = "muted" },
}

local STOP = "Stop working on these pull requests: run `sheprd chat rail prs-ready stop`, unmark this space with "
	.. '`sheprd space rename --remove-prefix "auto: "`, and make no more changes to them.'

local MAX_ACTIONS = 4

local function row(title: string, value: string, tone: string, spark: number?)
	return { title = title, value = value, dot = tone, spark = spark }
end

local function ci(checks: Checks)
	local total = checks.total .. (if checks.complete then "" else "+")
	if checks.total == 0 then
		return row("CI", "No checks yet", "muted")
	elseif checks.failed > 0 then
		local running = if checks.pending > 0 then `, {checks.pending} running` else ""
		return row("CI", `{checks.failed} of {total} failed{running}`, "danger")
	elseif checks.pending > 0 then
		local finished = checks.total - checks.pending
		return row("CI", `{finished} of {total} done`, "accent", finished * 100 // checks.total)
	elseif not checks.complete then
		return row("CI", `{total} passed so far`, "accent")
	end
	return row("CI", `{total} passed`, "success")
end

local function review(pull: Pull)
	local score = pull.score
	local open = pull.unresolved
	local talks = if open == 1 then "1 open conversation" else `{open} open conversations`
	if pull.changes_requested then
		return row("Review", "Changes requested", "danger")
	elseif open > 0 then
		return row("Review", if score then `{score}/5, {talks}` else talks, "warning")
	elseif score and score < 5 then
		return row("Review", `{score}/5`, "warning")
	elseif pull.decision == "REVIEW_REQUIRED" then
		return row("Review", if score then `{score}/5, needs approval` else "Needs approval", "accent")
	elseif score then
		return row("Review", `{score}/5`, "success")
	elseif pull.decision == "APPROVED" then
		return row("Review", "Approved", "success")
	end
	return row("Review", "None yet", "muted")
end

-- Nothing left for the agent to fix. A person's approval may still be missing.
local function ready(pull: Pull, state: string): boolean
	local checks = pull.checks
	if pull.state == "merged" then
		return true
	elseif pull.state == "closed" or pull.error or not checks then
		return false
	end
	-- A repository without CI never has checks; the agent says when it is done.
	local passed = checks.complete
		and checks.failed + checks.pending == 0
		and (checks.total > 0 or state == "done")
	return passed
		and not pull.conflicting
		and not pull.changes_requested
		and pull.unresolved == 0
		and (pull.score or 5) >= 5
end

local function heading(pull: Pull, state: string)
	local badge = { text = "Not ready", tone = "warning" }
	if pull.state == "merged" then
		badge = { text = "Merged", tone = "purple" }
	elseif pull.state == "closed" then
		badge = { text = "Closed", tone = "muted" }
	elseif ready(pull, state) then
		badge = { text = "Ready", tone = "success" }
	end
	return {
		title = pull.name,
		subtitle = pull.error and `Cannot ask GitHub: {pull.error}`,
		dot = badge.tone,
		badge = badge,
		action = { kind = "open_url", url = pull.url },
	}
end

local function section(pull: Pull, state: string)
	local items = { heading(pull, state) }
	if pull.state == "open" then
		local checks = pull.checks
		if checks then
			table.insert(items, ci(checks))
			table.insert(items, review(pull))
			table.insert(
				items,
				if pull.conflicting then row("Conflicts", "Yes", "danger") else row("Conflicts", "None", "success")
			)
		else
			for _, title in { "CI", "Review", "Conflicts" } do
				table.insert(items, row(title, "Looking…", "muted"))
			end
		end
	end
	return { type = "list", items = items }
end

return function(facts: Facts)
	local body = {}
	local total, done = 0, 0
	local merges = {}
	for _, pull in facts.pulls do
		table.insert(body, section(pull, facts.state))
		if pull.state ~= "closed" then
			total += 1
		end
		if ready(pull, facts.state) then
			done += 1
		end
		if pull.state == "open" then
			table.insert(merges, {
				label = `Merge #{pull.number}`,
				tone = "success",
				action = { kind = "merge_pull_request", url = pull.url },
				-- The app checks this live, so it shows only while it can merge.
				when = { { kind = "pr_ready", url = pull.url } },
			})
		end
	end
	if #facts.pulls == 0 then
		table.insert(body, {
			type = "text",
			tone = "muted",
			text = "No pull requests yet. Those the agent opens or pushes to show here.",
		})
	end
	if facts.state == "on" then
		table.insert(body, {
			type = "actions",
			buttons = { { label = "Stop", tone = "danger", action = { kind = "send", prompt = STOP } } },
		})
	elseif facts.state == "done" then
		for first = 1, #merges, MAX_ACTIONS do
			local buttons = table.move(merges, first, math.min(first + MAX_ACTIONS - 1, #merges), 1, {})
			table.insert(body, { type = "actions", buttons = buttons })
		end
	end
	return {
		id = "prs-ready",
		title = "Get PRs ready",
		badge = BADGES[facts.state],
		pinned = facts.state ~= "stopped",
		below_header = if total > 0
			then {
				label = `{done} of {total} PRs ready`,
				value = done,
				max = total,
				tone = if done == total then "success" else "accent",
			}
			else nil,
		body = body,
	}
end
