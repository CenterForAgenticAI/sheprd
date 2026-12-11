-- Draws nothing until its timer, and keeps a global of its own.
local ui = require("@herdr/ui")
shown = false
return herdr.mod {
  update = function(state, msg)
    if msg == "start" then return state, { herdr.timer(1, "show") } end
    shown = msg == "show"
  end,
  view = function()
    return if shown then ui.text("Ready") else nil
  end,
}
