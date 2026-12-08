#!/bin/sh
# Exercise the stock Moonframe mods with a synthetic local project.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
app="$root/crates/sheprd-gpui/moonframe"
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
cp -R "$app/app/components" "$fixture/components"
if [ ! -f "$fixture/components/commit-graph.luau" ]; then
    cat > "$fixture/components/commit-graph.luau" <<'EOF'
return component {
	title = "Commit graph test fixture",
	category = "Tests",
	description = "Stub for the application-provided commit graph.",
	build = function(_)
		return ui.text { "Commit graph" }
	end,
}
EOF
fi
{
    for pair in 'groups worktrees' 'details details'; do
        set -- $pair
        printf 'local %s = (function()\n' "$1"
        cat "$app/app/mods/$2/main.luau"
        printf '\nend)()\n'
    done
    cat "$app/tests/projects.luau"
} > "$fixture/main.luau"
"${MOONFRAME_BIN:-moonframe}" --no-user --check "$fixture"
