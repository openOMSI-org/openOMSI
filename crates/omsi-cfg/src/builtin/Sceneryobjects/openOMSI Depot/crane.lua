-- The bridge goes from place to place; its hook is let down over the passage at the back.
local STOPS = { { -13, -5.6, 3.4 }, { 3, -4, 0 }, { 11, -5.6, 3.0 }, { -5, 6, 0 }, { -9, -5.6, 3.6 }, { 6, 2, 0 } }
local TOP = 0.75
local state = {}

local function go(a, b, step)
  return a < b and math.min(a + step, b) or math.max(a - step, b)
end

omsi.on("object_init", function(id, kind, x, y, z)
  state[id] = { x = -13, y = -5.6, hook = TOP, stop = 1, wait = 4, px = x, py = y, pz = z }
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s then return end
  dt = math.min(dt, 0.1)
  local to = STOPS[s.stop]
  local there = s.x == to[1] and s.y == to[2]
  local runs = false
  if not there then
    if s.hook > TOP then
      s.hook = go(s.hook, TOP, 0.35 * dt)
    else
      s.x, s.y = go(s.x, to[1], 0.7 * dt), go(s.y, to[2], 0.5 * dt)
    end
    runs = true
  elseif s.wait > 0 then
    local down = math.max(TOP, to[3])
    if s.hook ~= down then
      s.hook, runs = go(s.hook, down, 0.35 * dt), true
    else
      s.wait = s.wait - dt
    end
  else
    s.stop, s.wait = s.stop % #STOPS + 1, 9
  end
  omsi.object.set_mesh(id, "crane_bridge", { x = s.x })
  omsi.object.set_mesh(id, "crane_trolley", { x = s.x, y = s.y })
  omsi.object.set_mesh(id, "crane_rope", { x = s.x, y = s.y, sz = s.hook })
  omsi.object.set_mesh(id, "crane_hook", { x = s.x, y = s.y, z = -s.hook - 0.28 })
  if runs and not s.sound then
    s.sound = omsi.audio.play("sound/crane.wav", { loop = true, volume = 0.35, range = 4, x = s.px + s.x, y = s.py, z = s.pz })
  elseif not runs and s.sound then
    omsi.audio.stop(s.sound)
    s.sound = nil
  elseif s.sound then
    omsi.audio.set(s.sound, { x = s.px + s.x, y = s.py + s.y, z = s.pz })
  end
end)

omsi.on("object_gone", function(id)
  if state[id] and state[id].sound then omsi.audio.stop(state[id].sound) end
  state[id] = nil
end)
