-- G makes a coffee: the cup fills, and a while later it is drunk.
local state = {}

local function show(id, s)
  omsi.object.set_visible(id, "coffee_cup", s.t ~= nil)
  omsi.object.set_visible(id, "coffee_drink", s.t ~= nil and s.t > 1.2)
end

omsi.on("object_init", function(id, kind, x, y, z)
  state[id] = { x = x, y = y, z = z }
  show(id, state[id])
end)

omsi.on("object_click", function(id)
  local s = state[id]
  if not s or s.t then return end
  s.t = 0
  show(id, s)
  omsi.audio.play("sound/coffee.wav", { volume = 0.5, range = 3, x = s.x, y = s.y, z = s.z + 1 })
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s or not s.t then return end
  s.t = s.t + dt
  if s.t > 20 then s.t = nil end
  show(id, s)
  if not s.t then return end
  local full = math.max(0, math.min(1, (s.t - 1.2) / 2.8))
  omsi.object.set_mesh(id, "coffee_drink", { z = 0.995 + 0.065 * full })
end)

omsi.on("object_gone", function(id) state[id] = nil end)
