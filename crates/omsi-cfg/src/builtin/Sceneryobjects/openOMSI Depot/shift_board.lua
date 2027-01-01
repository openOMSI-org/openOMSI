-- The screen answers with a click; the game opens the page (`[openomsi_use]`).
local state = {}

omsi.on("object_init", function(id, kind, x, y, z) state[id] = { x = x, y = y, z = z } end)

omsi.on("object_click", function(id)
  local s = state[id]
  if s then omsi.audio.play("sound/latch.wav", { volume = 0.3, range = 2, x = s.x, y = s.y, z = s.z + 1.3 }) end
end)

omsi.on("object_gone", function(id) state[id] = nil end)
