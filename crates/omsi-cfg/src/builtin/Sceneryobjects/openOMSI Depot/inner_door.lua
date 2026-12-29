-- A door on its hinge: a click opens it and shuts it again.
local state = {}

omsi.on("object_init", function(id, kind, x, y, z)
  state[id] = { at = 0, want = 0, x = x, y = y, z = z }
  omsi.object.set_solid(id, true)
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s or s.at == s.want then return end
  local step = math.min(dt, 0.1) / 0.7
  s.at = s.at < s.want and math.min(s.at + step, 1) or math.max(s.at - step, 0)
  omsi.object.set_mesh(id, "inner_door", { rz = -96 * s.at * s.at * (3 - 2 * s.at) })
  if s.at == 0 then omsi.audio.play("sound/latch.wav", { volume = 0.6, range = 2, x = s.x, y = s.y, z = s.z + 1 }) end
end)

omsi.on("object_click", function(id)
  local s = state[id]
  if not s then return end
  if not omsi.object.set_solid(id, s.want == 1) then return end -- somebody stands in it
  s.want = 1 - s.want
  if s.want == 1 then omsi.audio.play("sound/latch.wav", { volume = 0.6, range = 2, x = s.x, y = s.y, z = s.z + 1 }) end
end)

omsi.on("object_gone", function(id) state[id] = nil end)
