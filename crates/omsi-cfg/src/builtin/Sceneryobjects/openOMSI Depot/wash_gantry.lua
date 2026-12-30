-- The gantry runs up and down with its brushes turning while somebody is in the wash.
local state = {}

omsi.on("object_init", function(id, kind, x, y, z)
  state[id] = { y = 8, way = -1, turn = 0, spin = 0, near = 2.3, x = x, py = y, z = z }
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s then return end
  dt = math.min(dt, 0.1)
  local on = omsi.object.info(id).distance < 13
  s.spin = on and math.min(s.spin + dt / 1.5, 1) or math.max(s.spin - dt / 2.5, 0)
  if s.spin == 0 and s.still then return end
  s.still = s.spin == 0
  s.turn = (s.turn + 260 * s.spin * dt) % 360
  s.y = s.y + s.way * 0.75 * s.spin * dt
  if math.abs(s.y) > 8 then s.way = s.y > 0 and -1 or 1 end
  s.near = 2.3 - 0.45 * s.spin
  omsi.object.set_mesh(id, "gantry", { y = s.y })
  omsi.object.set_mesh(id, 2, { x = -s.near, y = s.y, rz = s.turn })
  omsi.object.set_mesh(id, 3, { x = s.near, y = s.y, rz = -s.turn })
  omsi.object.set_mesh(id, 4, { y = s.y, z = 4.35, rx = s.turn })
  if s.spin > 0 and not s.sound then
    s.sound = omsi.audio.play("sound/wash.wav", { loop = true, volume = 0, range = 5, x = s.x, y = s.py, z = s.z + 2 })
  elseif s.sound and s.spin == 0 then
    omsi.audio.stop(s.sound)
    s.sound = nil
  elseif s.sound then
    omsi.audio.set(s.sound, { volume = 0.7 * s.spin, y = s.py + s.y })
  end
end)

omsi.on("object_gone", function(id)
  if state[id] and state[id].sound then omsi.audio.stop(state[id].sound) end
  state[id] = nil
end)
