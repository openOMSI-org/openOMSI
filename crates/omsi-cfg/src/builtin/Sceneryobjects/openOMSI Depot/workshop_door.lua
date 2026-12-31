-- A sectional door: ten boards run up, round the bend and in under the roof.
local TRAVEL, SPEED = 4.95, 0.85
local BEND, R = 5.0, 0.45
local state = {}

local function on_rail(d)
  if d <= BEND then return 0, d end
  local t = (d - BEND) / R
  if t < math.pi / 2 then return -R * (1 - math.cos(t)), BEND + R * math.sin(t) end
  return -R - (d - BEND - R * math.pi / 2), BEND + R
end

local function board(id, mesh, d)
  local y0, z0 = on_rail(d)
  local y1, z1 = on_rail(d + 0.5)
  omsi.object.set_mesh(id, mesh, { y = y0, z = z0, rx = math.deg(math.atan(y0 - y1, z1 - z0)) })
end

local function lay(id, s)
  for i = 1, 10 do board(id, i, (i - 1) * 0.5 + s.at) end
  board(id, "door_foot", s.at)
end

omsi.on("object_init", function(id, kind, x, y, z, heading)
  local a = math.rad(heading)
  -- (two of the seven stand open in the morning)
  local n = math.floor(x / 8)
  local at = (n % 7 == 3 or n % 7 == 5) and TRAVEL or 0
  state[id] = { x = x, y = y, z = z, fx = math.sin(a), fy = math.cos(a), at = at, want = at, solid = true, blink = 0 }
  lay(id, state[id])
  state[id].solid = omsi.object.set_solid(id, true)
end)

omsi.on("object_frame", function(id, dt)
  local s = state[id]
  if not s then return end
  -- the bus the player drives opens the door its nose points at, or its tail on the way out
  local bx, by, _, heading = omsi.position()
  if bx then
    local hx, hy = math.sin(math.rad(heading)), math.cos(math.rad(heading))
    local dx, dy = bx + 5.5 * hx - s.x, by + 5.5 * hy - s.y
    local ahead, straight = dx * s.fx + dy * s.fy, hx * s.fx + hy * s.fy
    if math.abs(straight) > 0.6 and ahead > -28 and ahead < 11 then
      local aside = dx * s.fy - dy * s.fx - ahead / straight * (hx * s.fy - hy * s.fx)
      if math.abs(aside) < 2.2 then s.want = TRAVEL end
    end
  end
  local moving = math.abs(s.want - s.at) > 0.001
  s.blink = (s.blink + dt) % 1
  if moving then
    local step = SPEED * math.min(dt, 0.1)
    s.at = s.at < s.want and math.min(s.at + step, s.want) or math.max(s.at - step, s.want)
    lay(id, s)
    if not s.sound then
      s.sound = omsi.audio.play("sound/door_run.wav", { loop = true, volume = 0.7, range = 4, x = s.x, y = s.y, z = s.z + 4 })
    end
  elseif s.sound then
    omsi.audio.stop(s.sound)
    s.sound = nil
    omsi.audio.play("sound/door_stop.wav", { volume = 0.8, range = 4, x = s.x, y = s.y, z = s.z + 1 })
  end
  local solid = s.at < 4.2
  if solid ~= s.solid then
    if omsi.object.set_solid(id, solid) or not solid then
      s.solid = solid
    else
      s.want = TRAVEL -- somebody is under it
    end
  end
  local open = s.at > TRAVEL - 0.01
  omsi.object.set_visible(id, "door_green", open)
  omsi.object.set_visible(id, "door_red", not open and (not moving or s.blink < 0.5))
end)

omsi.on("object_click", function(id)
  local s = state[id]
  if s then s.want = s.want > 0 and 0 or TRAVEL end
end)

omsi.on("object_gone", function(id)
  if state[id] and state[id].sound then omsi.audio.stop(state[id].sound) end
  state[id] = nil
end)
