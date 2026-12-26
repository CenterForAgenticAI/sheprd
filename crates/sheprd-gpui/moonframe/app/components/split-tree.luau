-- A binary tree of resizable split panes (`row` / `column` splits down to
-- leaves), with built-in modifier-gated drag-and-drop (Cmd on macOS, Ctrl
-- elsewhere) so users can move panes from anywhere inside a pane — including
-- over a live terminal, chat or editor — without fighting text selection.
-- Drop near an edge (left/right/top/bottom) to re-split, or on the center to
-- swap; `drop_target` + `drop_zone` draws the live translucent target highlight.
-- Adapted from Moonframe 1.10's `split-tree` component with optional initial
-- `size` hints per node for Sheprd's sidebar & top-deck layouts.

export type TreeNode = {
	id: string,
	-- `"row"` (horizontal split) or `"column"` (vertical split); anything else
	-- is treated as a leaf pane.
	kind: string?,
	title: string?,
	size: number?,
	a: TreeNode?,
	b: TreeNode?,
}

type Props = {
	root: TreeNode,
	panes: { [string]: any }?,
	render: ((leaf: TreeNode) -> any)?,
	labels: { [string]: string }?,
	zoomed: string?,
	min_width: number?,
	min_height: number?,
	divider: boolean?,
	carry_on: (string | boolean)?,
	carry_end: any,
	accept: any,
	scope: string?,
	drop_target: string?,
	drop_zone: string?,
	drop_area: Area?,
	drop_label: string?,
	movable: boolean?,
	to: string?,
	height: number?,
}

local DROP_AREAS: { [string]: Area } = {
	left = { left = 0, top = 0, width = 0.5, height = 1 },
	right = { left = 0.5, top = 0, width = 0.5, height = 1 },
	top = { left = 0, top = 0, width = 1, height = 0.5 },
	bottom = { left = 0, top = 0.5, width = 1, height = 0.5 },
	center = { left = 0, top = 0, width = 1, height = 1 },
}

local ZONE_LABELS: { [string]: string } = {
	left = "◧ Split Left",
	right = "◨ Split Right",
	top = "⬒ Split Top",
	bottom = "⬓ Split Bottom",
	center = "⇄ Swap Panes",
}

local function find_leaf(node: TreeNode, id: string): TreeNode?
	if node.kind ~= "row" and node.kind ~= "column" then
		return if node.id == id then node else nil
	end
	local left = if node.a then find_leaf(node.a, id) else nil
	if left then
		return left
	end
	return if node.b then find_leaf(node.b, id) else nil
end

local function accept_for(spec: any, leaf: TreeNode, scope: string?): any
	if spec == nil then
		return nil
	end
	if type(spec) == "function" then
		local make: (TreeNode) -> any = spec
		return make(leaf)
	end
	if type(spec) == "table" then
		local copy = table.clone(spec)
		copy.target = leaf.id
		if scope ~= nil and copy.scope == nil then
			copy.scope = scope
		end
		return copy
	end
	return { action = spec, target = leaf.id, scope = scope }
end

return component {
	title = "Split tree",
	category = "Layout",
	icon = "layout-grid",
	description = "Resizable binary split tree of panes with modifier-gated drag-to-move (Cmd-drag over any pane, including terminals) and 5-zone drop preview.",
	when = "A tiled workspace of movable panes where users resize, zoom and rearrange panes with Cmd-drag.",
	props = {
		["root"] = "binary tree `{ id, kind = 'row' | 'column' | 'leaf', a?, b?, title?, size? }`",
		["panes"] = "map of leaf `id` -> element to draw inside each leaf",
		["render"] = "optional `(leaf) -> Element` builder for leaves not in `panes`",
		["labels"] = "optional map of leaf `id` -> compact drag chip text",
		["zoomed"] = "leaf `id` shown full-bleed instead of the full tree",
		["min_width"] = "minimum width in pixels for horizontal splits (default 160)",
		["min_height"] = "minimum height in pixels for vertical splits (default 90)",
		["divider"] = "false hides hairlines until hovered (default true)",
		["carry_on"] = "modifier key gating whole-pane drag (`secondary` default, `cmd`, `alt`, `ctrl`, `shift`, or `false`)",
		["carry_end"] = "msg sent when a pane drag finishes (`drop`, `outside`, `cancel`)",
		["accept"] = "string, table template, or `(leaf) -> msg` for each leaf's `accept` drop handler",
		["scope"] = "optional scope tag added to carried payloads so targets can ignore foreign drags",
		["drop_target"] = "leaf `id` currently hovered by a carried pane",
		["drop_zone"] = "highlighted zone on `drop_target`: `left`, `right`, `top`, `bottom`, or `center`",
		["drop_area"] = "optional tree-wide normalized `{ left, top, width, height }` drop preview overlay",
		["drop_label"] = "optional text badge rendered inside the active drop preview overlay",
		["movable"] = "highlights leaves while the move modifier is held (`app.modifiers.secondary`)",
		["to"] = "mod to send `accept` and `carry_end` msgs to",
		["height"] = "fixed height in pixels; leave unset to grow",
	},
	styles = {
		[".split-tree-leaf"] = { border = "all", border_color = "background/0", gap = 0 },
		[".split-tree-movable"] = { border_color = "accent/70", radius = 8 },
		[".split-tree-veil"] = { background = "accent/6", radius = 8 },
		[".split-tree-handle"] = {
			background = "card/95",
			border = "all",
			border_color = "accent/75",
			radius = 12,
			padding = { 8, 14 },
			shadow = "0 10px 28px -8px #00000038, 0 2px 6px #0000001a",
		},
		[".split-tree-drop"] = { background = "accent/22", border = "all", border_color = "accent", radius = 10 },
		[".split-tree-drop-pill"] = {
			background = "accent",
			color = "accent-foreground",
			radius = 999,
			padding = { 6, 14 },
			shadow = "0 8px 20px -6px #00000040",
		},
	},
	example = {
		height = 240,
		root = {
			id = "s1",
			kind = "row",
			a = { id = "a", kind = "leaf", title = "Mobile Agent View", size = 160 },
			b = { id = "b", kind = "leaf", title = "Active Workspace" },
		},
		panes = {
			a = ui.column { grow = true, padding = "normal", surface = "secondary", ui.text { "Mobile Agent View", weight = "medium" } },
			b = ui.column { grow = true, padding = "normal", surface = "secondary", ui.text { "Active Workspace", weight = "medium" } },
		},
	},

	build = function(props: Props)
		local min_w = props.min_width or 160
		local min_h = props.min_height or 90
		local divider = props.divider ~= false
		local carry_on: string? = if props.carry_on == false
			then nil
			elseif type(props.carry_on) == "string" then props.carry_on
			else "secondary"

		local function draw_leaf(leaf: TreeNode): Element
			local body = if props.panes and props.panes[leaf.id] ~= nil
				then props.panes[leaf.id]
				elseif props.render then props.render(leaf)
				else ui.column { grow = true }
			local label = if props.labels and props.labels[leaf.id]
				then props.labels[leaf.id]
				else (leaf.title or leaf.id)
			local area = if props.drop_area == nil and props.drop_target == leaf.id and props.drop_zone
				then DROP_AREAS[props.drop_zone]
				else nil
			local classes = if props.movable
				then { "split-tree-leaf", "split-tree-movable" }
				else "split-tree-leaf"
			local accept_msg = accept_for(props.accept, leaf, props.scope)
			local sends = accept_msg ~= nil or (carry_on ~= nil and props.carry_end ~= nil)
			local carried_data = if carry_on ~= nil
				then { pane = leaf.id, scope = props.scope }
				else nil
			local drop_text = props.drop_label or (props.drop_zone and ZONE_LABELS[props.drop_zone]) or "Drop Here"
			local movable_badge = if props.movable and carry_on ~= nil and props.drop_target == nil and props.drop_area == nil then
				ui.row {
					class = "split-tree-veil",
					area = { left = 0, top = 0, width = 1, height = 1 },
					align = "center",
					justify = "center",
					ui.column {
						class = "split-tree-handle",
						align = "center",
						gap = "none",
						ui.row {
							align = "center",
							gap = "small",
							ui.icon { "grip-vertical", size = "small", tone = "accent" },
							ui.text { label, weight = "bold" },
						},
						ui.text { "Drag to reorder or split", size = "small", tone = "muted" },
					},
				}
			else false
			return ui.column {
				class = classes,
				grow = true,
				gap = "none",
				carry = carried_data,
				carry_on = carry_on :: any,
				carry_label = if carry_on ~= nil then label else nil,
				carry_end = if carry_on ~= nil then props.carry_end else nil,
				accept = accept_msg,
				to = if sends then props.to else nil,
				body,
				movable_badge,
				area and ui.row {
					class = "split-tree-drop",
					area = area,
					align = "center",
					justify = "center",
					ui.row {
						class = "split-tree-drop-pill",
						align = "center",
						ui.text { drop_text, size = "small", weight = "bold" },
					},
				},
			}
		end

		local function draw(node: TreeNode): Element
			local a, b = node.a, node.b
			if node.kind == "row" and a and b then
				return ui.hsplit {
					id = node.id,
					divider = divider,
					ui.pane { size = a.size, min = min_w, draw(a) },
					ui.pane { size = b.size, min = min_w, draw(b) },
				}
			elseif node.kind == "column" and a and b then
				return ui.vsplit {
					id = node.id,
					divider = divider,
					ui.pane { size = a.size, min = min_h, draw(a) },
					ui.pane { size = b.size, min = min_h, draw(b) },
				}
			end
			return draw_leaf(node)
		end

		local target = if props.zoomed then find_leaf(props.root, props.zoomed) else nil
		local tree = draw(target or props.root)
		local global_drop_text = props.drop_label or (props.drop_zone and ZONE_LABELS[props.drop_zone]) or "Drop Here"
		local overlay = props.drop_area and ui.row {
			class = "split-tree-drop",
			area = props.drop_area,
			align = "center",
			justify = "center",
			ui.row {
				class = "split-tree-drop-pill",
				align = "center",
				ui.text { global_drop_text, size = "small", weight = "bold" },
			},
		}
		if props.height then
			return ui.column { height = props.height, gap = "none", tree, overlay or false }
		end
		if overlay then
			return ui.column { grow = true, gap = "none", tree, overlay }
		end
		return tree
	end,
}
