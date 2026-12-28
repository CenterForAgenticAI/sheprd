local ui = require("@sheprd/ui")
return sheprd.mod {
  view = function()
    return ui.row {
      ui.button { label = "Merge PR #8", name = "pull-request", filled = true,
        shell = "gh pr merge 8 --repo acme/api --squash" },
      ui.button { label = "Run the tests", shell = "just test", disabled = true },
    }
  end,
}
