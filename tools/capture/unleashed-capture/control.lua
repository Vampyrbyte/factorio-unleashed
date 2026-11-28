-- Unleashed Capture: the game's screenshots of a view, on request, for tools/capture.
--
-- A request is a JSON datagram on the game's Lua UDP port (the bridge's; it ignores message types it
-- doesn't know):
--   {"t":"shot", "id":N, "x":X, "y":Y, "zoom":Z, "w":W, "h":H, "path":"capture/NAME.png",
--    "daytime":0, "water_tick":0}
-- The screenshot is taken with no GUI, no alt-mode, no clouds or fog, at the given time of day, and
-- written to script-output/<path>. The reply, to the sender, is
--   {"t":"shot_queued", "id":N, "tick":T}
-- as soon as it's queued: the file appears a little later (the caller waits for it).
--
-- A test scene, only when asked:
--   {"t":"scene", "id":N, "name":"transitions", "x":X, "y":Y}
-- paints shapes of several tiles on plain sand around X,Y (clearing decoratives, trees and rocks
-- there) so every transition piece shows up; "water" paints a plain pond of `tile` (default
-- water); "entities" a grid of common base entities and belt runs on sand. The reply is
-- {"t":"scene_done", "id":N}.
--
-- Freeplay's intro dialog (which pauses single-player) and crash site are turned off in new games.
-- Nothing here changes the game otherwise.

local function quiet_freeplay()
  local fp = remote.interfaces["freeplay"]
  if fp then
    if fp["set_skip_intro"] then remote.call("freeplay", "set_skip_intro", true) end
    if fp["set_disable_crashsite"] then remote.call("freeplay", "set_disable_crashsite", true) end
  end
end

script.on_init(quiet_freeplay)

local function reply(port, who, msg)
  pcall(helpers.send_udp, port, helpers.table_to_json(msg), who)
end

local function shot(msg, event)
  local surface = game.surfaces[msg.surface or "nauvis"]
  if not surface then
    return { t = "shot_error", id = msg.id, error = "no surface " .. tostring(msg.surface) }
  end
  local path = tostring(msg.path or "capture/shot.png")
  if path:find("%.%.") then
    return { t = "shot_error", id = msg.id, error = "bad path" }
  end
  game.take_screenshot {
    surface = surface,
    position = { tonumber(msg.x) or 0, tonumber(msg.y) or 0 },
    resolution = { tonumber(msg.w) or 1024, tonumber(msg.h) or 1024 },
    zoom = tonumber(msg.zoom) or 1,
    path = path,
    show_gui = false,
    show_entity_info = false,
    show_cursor_building_preview = false,
    anti_alias = false,
    hide_clouds = true,
    hide_fog = true,
    hide_health_bars = true,
    daytime = tonumber(msg.daytime) or 0,
    water_tick = tonumber(msg.water_tick) or 0,
    force_render = true,
  }
  game.set_wait_for_screenshots_to_finish()
  return { t = "shot_queued", id = msg.id, tick = game.tick, path = path }
end

-- Shapes that between them need every transition piece: single tile (O), bar (U), block (sides,
-- outer corners), ring (O in the hole), L (inner corner), diagonal (outer corners), a gap open on one
-- side (U) and a gap between two (double side).
local SHAPES = {
  { "#" },
  { "###" },
  { "###", "###", "###" },
  { "###", "#.#", "###" },
  { "#..", "#..", "###" },
  { "#.", ".#" },
  { "#.#", "###" },
  { "#.#" },
}
local ROWS = { "concrete", "refined-concrete", "stone-path", "grass-1", "hazard-concrete-left", "water" }

local function clear(surface, area)
  for _, e in pairs(surface.find_entities_filtered { area = area, type = { "tree", "simple-entity", "fish" } }) do
    e.destroy()
  end
  surface.destroy_decoratives { area = area }
end

-- A plain pond: 48 x 48 tiles of water around X,Y (no shore in a 1024 px view at zoom 1).
local function water_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 24, cy - 24 }, { cx + 24, cy + 24 } }
  clear(surface, area)
  local tiles = {}
  for y = cy - 24, cy + 23 do
    for x = cx - 24, cx + 23 do
      tiles[#tiles + 1] = { name = msg.tile or "water", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, true, true, false)
  return { t = "scene_done", id = msg.id }
end

-- A grid of common entities on sand, left to right in rows: (name, direction) pairs. Belts get a
-- short run so their joins show.
local ENTITIES = {
  { "wooden-chest" }, { "iron-chest" }, { "steel-chest" },
  { "burner-inserter", defines.direction.east }, { "inserter", defines.direction.north },
  { "long-handed-inserter", defines.direction.west }, { "fast-inserter", defines.direction.south },
  { "bulk-inserter", defines.direction.north },
  { "small-electric-pole" }, { "medium-electric-pole" }, { "big-electric-pole" }, { "substation" },
  { "stone-furnace" }, { "steel-furnace" }, { "electric-furnace" },
  { "assembling-machine-1" }, { "assembling-machine-2" }, { "assembling-machine-3" },
  { "burner-mining-drill", defines.direction.south }, { "electric-mining-drill", defines.direction.south },
  { "boiler", defines.direction.north }, { "steam-engine", defines.direction.north },
  { "lab" }, { "radar" }, { "solar-panel" }, { "accumulator" },
  { "chemical-plant" }, { "oil-refinery" }, { "storage-tank" },
  { "pipe" }, { "pipe-to-ground", defines.direction.east },
  { "stone-wall" }, { "gun-turret" }, { "small-lamp" }, { "roboport" }, { "beacon" },
  { "underground-belt", defines.direction.east }, { "splitter", defines.direction.north },
}
local BELTS = { "transport-belt", "fast-transport-belt", "express-transport-belt" }

local function entities_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local w, h = 44, 34
  local x0, y0 = cx - w / 2, cy - h / 2
  local area = { { x0 - 2, y0 - 2 }, { x0 + w + 2, y0 + h + 2 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = y0 - 2, y0 + h + 1 do
    for x = x0 - 2, x0 + w + 1 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local x, y, row = x0, y0, 0
  local placed, failed = 0, {}
  local function put(name, px, py, direction)
    local e = surface.create_entity { name = name, position = { px, py }, direction = direction, force = "player" }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
  end
  for _, spec in ipairs(ENTITIES) do
    local proto = prototypes.entity[spec[1]]
    if proto then
      local tw, th = proto.tile_width, proto.tile_height
      if x + tw > x0 + w then
        x, y, row = x0, y + row + 1, 0
      end
      put(spec[1], x + tw / 2, y + th / 2, spec[2])
      x = x + tw + 1
      row = math.max(row, th)
    else
      failed[#failed + 1] = spec[1]
    end
  end
  -- Belt runs: a straight line east, then a turn south.
  y = y + row + 1
  for i, name in ipairs(BELTS) do
    local by = y + (i - 1) * 2
    for k = 0, 5 do put(name, x0 + k + 0.5, by + 0.5, defines.direction.east) end
    put(name, x0 + 6.5, by + 0.5, defines.direction.south)
    put(name, x0 + 6.5, by + 1.5, defines.direction.south)
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

local function scene(msg)
  local surface = game.surfaces[msg.surface or "nauvis"]
  if msg.name == "water" then
    return water_scene(msg, surface)
  end
  if msg.name == "entities" then
    return entities_scene(msg, surface)
  end
  if msg.name ~= "transitions" then
    return { t = "scene_error", id = msg.id, error = "unknown scene " .. tostring(msg.name) }
  end
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local w, h = #SHAPES * 5 + 3, #ROWS * 5 + 3
  local x0, y0 = cx - math.floor(w / 2), cy - math.floor(h / 2)
  local area = { { x0 - 2, y0 - 2 }, { x0 + w + 2, y0 + h + 2 } }
  for _, e in pairs(surface.find_entities_filtered { area = area, type = { "tree", "simple-entity" } }) do
    e.destroy()
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = y0 - 2, y0 + h + 1 do
    for x = x0 - 2, x0 + w + 1 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  -- correct_tiles on: without it the game draws no transitions for these tiles at all.
  surface.set_tiles(tiles, true, false, false, false)
  tiles = {}
  for r, name in ipairs(ROWS) do
    for s, shape in ipairs(SHAPES) do
      for dy, line in ipairs(shape) do
        for dx = 1, #line do
          if line:sub(dx, dx) == "#" then
            local x, y = x0 + 2 + (s - 1) * 5 + dx - 1, y0 + 2 + (r - 1) * 5 + dy - 1
            tiles[#tiles + 1] = { name = name, position = { x, y } }
          end
        end
      end
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  return { t = "scene_done", id = msg.id }
end

script.on_event(defines.events.on_udp_packet_received, function(event)
  local ok, msg = pcall(helpers.json_to_table, event.payload)
  if not ok or type(msg) ~= "table" or (msg.t ~= "shot" and msg.t ~= "scene") then
    return
  end
  local ok2, answer = pcall(msg.t == "shot" and shot or scene, msg, event)
  if not ok2 then
    answer = { t = "shot_error", id = msg.id, error = tostring(answer) }
  end
  -- Sent by the server in multiplayer (instance 0), by the local game in single-player (as the bridge does).
  reply(event.source_port, game.is_multiplayer() and 0 or nil, answer)
end)

-- Without the bridge nobody reads the socket: read it here then.
script.on_event(defines.events.on_tick, function()
  if not script.active_mods["unleashed-bridge"] then
    pcall(helpers.recv_udp)
  end
end)
