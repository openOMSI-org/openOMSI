-- Two glass leaves that part for whoever comes near.
local state = {}

omsi.on("object_init", function(id, kind, x, y, z)
  state[id] = { at = 0, x = x, y = y, z = z }
  omsi.object.set_solid(id, true)
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s then return end
  local near = omsi.object.info(id).distance < (s.open and 5 or 4)
  if near ~= (s.open or false) and omsi.object.set_solid(id, not near) then
    s.open = near
    omsi.audio.play("sound/glass.wav", { volume = 0.5, range = 3, x = s.x, y = s.y, z = s.z + 2 })
  end
  local want = s.open and 1 or 0
  if s.at == want then return end
  local step = math.min(dt, 0.1) / 0.9
  s.at = s.at < want and math.min(s.at + step, 1) or math.max(s.at - step, 0)
  local slide = 1.03 * s.at * s.at * (3 - 2 * s.at)
  omsi.object.set_mesh(id, "lobby_door_r", { x = slide })
  omsi.object.set_mesh(id, "lobby_door_l", { x = -slide })
end)

omsi.on("object_gone", function(id) state[id] = nil end)
