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
-- water); "entities" a grid of common base entities and belt runs on sand; "wires" pairs of
-- poles joined by copper wire at several lengths and angles; "lamps" two rows of lamps lit from an
-- endless power source (electric-energy-interface), between a few machines. The reply is {"t":"scene_done", "id":N}.
--
-- Moving the player, for a person to look at a view (look.py):
--   {"t":"goto", "id":N, "x":X, "y":Y, "zoom":Z}
-- teleports the first player's character to X,Y and sets their zoom; the reply is
-- {"t":"goto_done", "id":N}.
--
-- The time of day, only when asked (for night shots, so lamps light as they would then):
--   {"t":"daytime", "id":N, "daytime":D}
-- sets the surface's daytime to D (0 noon, 0.5 midnight) and freezes it; the reply is
-- {"t":"daytime_set", "id":N, "darkness":...}.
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

-- Pairs of poles, each joined only to its partner: {name, x1, y1, x2, y2} relative to the centre.
-- Lengths 1 to 30 tiles, level, upright, diagonal and steep, to see how wires sag.
local WIRE_PAIRS = {
  { "small-electric-pole", -30, -16, -29, -16 }, { "small-electric-pole", -26, -16, -24, -16 },
  { "small-electric-pole", -21, -16, -18, -16 }, { "small-electric-pole", -15, -16, -10, -16 },
  { "small-electric-pole", -7, -16, 0, -16 }, { "small-electric-pole", 4, -19, 4, -14 },
  { "small-electric-pole", 8, -19, 12, -15 }, { "small-electric-pole", 16, -15, 20, -19 },
  { "small-electric-pole", 24, -19, 26, -13 },
  { "big-electric-pole", -30, -4, -26, -4 }, { "big-electric-pole", -22, -4, -14, -4 },
  { "big-electric-pole", -10, -4, 6, -4 }, { "big-electric-pole", -30, 10, 0, 10 },
  { "big-electric-pole", 12, 0, 12, 16 }, { "big-electric-pole", 18, 2, 30, 14 },
}

local function wires_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 36, cy - 24 }, { cx + 36, cy + 24 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 24, cy + 23 do
    for x = cx - 36, cx + 35 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local pairs_made, failed = {}, {}
  for _, p in ipairs(WIRE_PAIRS) do
    -- A 1x1 pole's centre is mid-tile; a 2x2 one's on the corner.
    local half = prototypes.entity[p[1]].tile_width % 2 == 1 and 0.5 or 0
    local a = surface.create_entity { name = p[1], position = { cx + p[2] + half, cy + p[3] + half }, force = "player" }
    local b = surface.create_entity { name = p[1], position = { cx + p[4] + half, cy + p[5] + half }, force = "player" }
    if a and b then pairs_made[#pairs_made + 1] = { a, b } else failed[#failed + 1] = p[1] end
  end
  local copper = defines.wire_connector_id.pole_copper
  for _, ab in ipairs(pairs_made) do
    ab[1].get_wire_connector(copper, true).disconnect_all()
    ab[2].get_wire_connector(copper, true).disconnect_all()
  end
  for _, ab in ipairs(pairs_made) do
    ab[1].get_wire_connector(copper, true).connect_to(ab[2].get_wire_connector(copper, true))
  end
  return { t = "scene_done", id = msg.id, failed = failed }
end

-- Lamps in two rows, powered by an electric-energy-interface through medium poles, with machines
-- above and below so their light falls on something.
local function lamps_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local w, h = 40, 24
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
  local placed, failed = 0, {}
  local function put(name, px, py)
    local e = surface.create_entity { name = name, position = { px, py }, force = "player" }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  local source = put("electric-energy-interface", x0 + 1, cy)
  if source then
    source.power_production = 1e9
    source.electric_buffer_size = 1e9
  end
  for i = 0, 5 do
    local x = x0 + 4.5 + i * 6
    put("medium-electric-pole", x, cy + 0.5)
    put("small-lamp", x + 1, cy - 1.5)
    put("small-lamp", x + 1, cy + 2.5)
  end
  for i = 0, 4 do
    -- Centres on the tile grid: odd-sized entities (3x3 assembler, 1x1 chests) mid-tile, the 2x2
    -- furnace on a tile corner.
    local x = x0 + 8 + i * 6
    if i % 2 == 0 then
      put("assembling-machine-1", x + 0.5, cy - 6.5)
      put("stone-furnace", x, cy + 7)
    else
      put("iron-chest", x + 0.5, cy - 6.5)
      put("wooden-chest", x + 0.5, cy + 7.5)
    end
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

local function set_daytime(msg)
  local surface = game.surfaces[msg.surface or "nauvis"]
  local d = tonumber(msg.daytime) or 0
  surface.daytime = d - math.floor(d)
  surface.freeze_daytime = true
  return { t = "daytime_set", id = msg.id, darkness = surface.darkness }
end

local function scene(msg)
  local surface = game.surfaces[msg.surface or "nauvis"]
  if msg.name == "lamps" then
    return lamps_scene(msg, surface)
  end
  if msg.name == "water" then
    return water_scene(msg, surface)
  end
  if msg.name == "entities" then
    return entities_scene(msg, surface)
  end
  if msg.name == "wires" then
    return wires_scene(msg, surface)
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

local function goto_view(msg)
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  player.teleport({ tonumber(msg.x) or 0, tonumber(msg.y) or 0 })
  player.zoom = tonumber(msg.zoom) or 1
  return { t = "goto_done", id = msg.id }
end

local HANDLERS = { shot = shot, scene = scene, ["goto"] = goto_view, daytime = set_daytime }

script.on_event(defines.events.on_udp_packet_received, function(event)
  local ok, msg = pcall(helpers.json_to_table, event.payload)
  if not ok or type(msg) ~= "table" or not HANDLERS[msg.t] then
    return
  end
  local ok2, answer = pcall(HANDLERS[msg.t], msg, event)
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
