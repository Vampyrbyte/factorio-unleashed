-- Unleashed Capture: the game's screenshots of a view, on request, for tools/capture.
--
-- A request is a JSON datagram on the game's Lua UDP port (the bridge's; it ignores message types it
-- doesn't know):
--   {"t":"shot", "id":N, "x":X, "y":Y, "zoom":Z, "w":W, "h":H, "path":"capture/NAME.png",
--    "daytime":0, "water_tick":0, "at":T}
-- The screenshot is taken with no GUI, no alt-mode, no clouds or fog, at the given time of day, and
-- written to script-output/<path>. The reply, to the sender, is
--   {"t":"shot_queued", "id":N, "tick":T}
-- as soon as it's queued: the file appears a little later (the caller waits for it).
-- The optional "at":T takes the screenshot in the on_tick of tick T instead, and the reply comes then. A
-- request sent again while it waits is ignored (no reply), and one for a tick that has passed is a shot_error.
--
-- A test scene, only when asked:
--   {"t":"scene", "id":N, "name":"transitions", "x":X, "y":Y}
-- paints shapes of several tiles on plain sand around X,Y (clearing decoratives, trees and rocks
-- there) so every transition piece shows up; "water" paints a plain pond of `tile` (default
-- water); "entities" a grid of common base entities and belt runs on sand; "wires" pairs of
-- poles joined by copper wire at several lengths and angles; "lamps" two rows of lamps lit from an
-- endless power source (electric-energy-interface), between a few machines. The reply is {"t":"scene_done", "id":N}.
-- "machines" working and idle machines around X,Y, kept working by the mod, and a steam engine on its own network.
-- "logistics" belts carrying items, fed and emptied by inserters, kept running by the mod.
-- "inserter_stress" about 560 plain inserters taking from loader-fed belts into chests that delete what they get.
-- "movers" biters walking to and fro, a car driving a circle and a character walking a square,
-- kept moving by the mod.
-- "ghosts" / "ghosts-bare" ghosts beside real entities on grass, and the same without the ghosts.
-- "pipe-ends" four lone pipes to ground facing each way, as ghosts and real.
-- "pipe-joins" ghosts of fluid entities, lone and beside pipes and other ghosts; the reply's `ends` has the pipe
-- connections the game reports for each.
-- "joined-shapes" walls, gates, heat pipes and pipes joined in every way, some ghosts; the reply's `ends` has the
-- neighbours the game gives each.
-- "cliffs" every cliff piece, eight of each; the reply's `ends` has their orientations and positions.
-- "open-gates" gates held open between walls, and the same closed.
-- "preview" belts for held-item previews: a lone north belt, two north belts side by side, another lone north belt, an east belt, and north ghost belts (lone and a pair).
-- "splitters" three splitters fed and emptied by loaders on infinity chests: an output priority, a
-- blocked output and saturated inputs.
--
-- The game's fast-replace table (capture.py --fast-replace-table):
--   {"t":"fast_replace", "id":N, "x":X, "y":Y, "path":"capture/fast-replace.json", "run":TOKEN}
-- "run" is a token unique to the caller's run, so a repeat of the same request is answered from the last
-- reply (and a request from a later run isn't).
-- clears a patch of grass at X,Y, places each layout of belts, undergrounds and splitters there, and
-- holds a belt, underground or splitter (basic and fast tier) over them in every facing and spot that
-- touches them. It writes
-- a JSON array of rows to script-output/<path>, and the reply is
--   {"t":"fast_replace_done", "id":N, "path":PATH, "rows":COUNT, "failed":[...]}
-- ("failed" lists the layouts that didn't place, with the error). A row's fast_replace and cursor are the game's
-- answers, or "error: ..." if the call raised; placed_actual is the direction the game gave the layout's
-- first entity (placed_dir is the one it was asked for).

-- Moving the player, for a person to look at a view (look.py):
--   {"t":"goto", "id":N, "x":X, "y":Y, "zoom":Z}
-- teleports the first player's character to X,Y and sets their zoom; the reply is
-- {"t":"goto_done", "id":N, "x":X, "y":Y}, where X,Y is where the player stands after the teleport.
--
-- The time of day, only when asked (for night shots, so lamps light as they would then):
--   {"t":"daytime", "id":N, "daytime":D}
-- sets the surface's daytime to D (0 noon, 0.5 midnight) and freezes it; the reply is
-- {"t":"daytime_set", "id":N, "darkness":...}.
--
-- A magenta square over the tile centred on X,Y, on top of everything (the window grab finds the
-- cursor tile by it):
--   {"t":"mark", "id":N, "x":X, "y":Y}
-- {"t":"mark"} removes it; the reply, either way, is {"t":"mark_done", "id":N}.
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

-- The tick after which a hand put in the cursor for a screenshot is cleared.
local clear_cursor_at = nil

-- A shot with "at" waits for its tick: pending_shot is {msg, port} until on_tick takes it, and
-- answered_shot is {id, port, answer} afterwards, so a request sent again (its reply was lost) gets the same answer.
local pending_shot = nil
local answered_shot = nil

local function shot(msg, event)
  local surface = game.surfaces[msg.surface or "nauvis"]
  if not surface then
    return { t = "shot_error", id = msg.id, error = "no surface " .. tostring(msg.surface) }
  end
  local path = tostring(msg.path or "capture/shot.png")
  if path:find("%.%.") then
    return { t = "shot_error", id = msg.id, error = "bad path" }
  end
  local hand = msg.hand
  if hand ~= nil then
    if not prototypes.item[hand] then
      return { t = "shot_error", id = msg.id, error = "no item " .. tostring(hand) }
    end
    local player = game.get_player(1)
    if not (player and player.connected) then
      return { t = "shot_error", id = msg.id, error = "no player" }
    end
    player.cursor_stack.set_stack { name = hand, count = 1 }
    clear_cursor_at = game.tick + 1
  end
  game.take_screenshot {
    surface = surface,
    position = { tonumber(msg.x) or 0, tonumber(msg.y) or 0 },
    resolution = { tonumber(msg.w) or 1024, tonumber(msg.h) or 1024 },
    zoom = tonumber(msg.zoom) or 1,
    path = path,
    show_gui = false,
    show_entity_info = false,
    show_cursor_building_preview = hand ~= nil,
    anti_alias = false,
    hide_clouds = true,
    hide_fog = true,
    hide_health_bars = false,
    daytime = tonumber(msg.daytime) or 0,
    water_tick = tonumber(msg.water_tick) or 0,
    force_render = true,
  }
  game.set_wait_for_screenshots_to_finish()
  return { t = "shot_queued", id = msg.id, tick = game.tick, path = path }
end

-- The `shot` request, which may wait for its tick ("at"). It returns nil while it waits: the reply is sent by
-- on_tick, and a request sent again before then gets no reply.
local function shot_request(msg, event)
  if msg.at == nil then return shot(msg) end
  local port = event.source_port
  if answered_shot and answered_shot.id == msg.id and answered_shot.port == port then
    return answered_shot.answer
  end
  if pending_shot and pending_shot.msg.id == msg.id and pending_shot.port == port then
    return nil
  end
  local at = tonumber(msg.at)
  if not at or at <= game.tick then
    return { t = "shot_error", id = msg.id, error = "tick " .. tostring(msg.at) .. " has passed (now " .. game.tick .. ")" }
  end
  pending_shot = { msg = msg, port = port }
  return nil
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
    -- Belts that meet head-on, and back to back, across and upright.
    put(name, x0 + 9.5, by + 0.5, defines.direction.east)
    put(name, x0 + 10.5, by + 0.5, defines.direction.west)
    put(name, x0 + 13.5, by + 0.5, defines.direction.west)
    put(name, x0 + 14.5, by + 0.5, defines.direction.east)
    put(name, x0 + 17.5, by + 0.5, defines.direction.south)
    put(name, x0 + 17.5, by + 1.5, defines.direction.north)
    put(name, x0 + 20.5, by + 0.5, defines.direction.north)
    put(name, x0 + 20.5, by + 1.5, defines.direction.south)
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

-- Runs one step of keeping a machine working. A step that fails (a refused insert, say) is skipped.
local function step(f)
  pcall(f)
end

-- Starts automation again when the force has no research going, so the scene's labs keep working.
local function ensure_research()
  if storage.all_researched then
    return -- a play case's setup researched everything: keep it so
  end
  local force = game.forces.player
  if force.current_research == nil then
    force.technologies["automation"].researched = false
    force.add_research("automation")
  end
end

-- Ingredients in and output out (and fuel and steam for the burner and power machines), so the
-- machines keep working as they would in a factory.
local function keep_one(e)
  local kind = e.type
  if kind == "assembling-machine" then
    step(function() e.insert { name = "iron-plate", count = 20 } end)
    step(function() e.get_output_inventory().clear() end)
  elseif kind == "furnace" then
    if e.get_fuel_inventory() then
      step(function() e.insert { name = "coal", count = 5 } end)
    end
    step(function() e.insert { name = "iron-ore", count = 20 } end)
    step(function() e.get_output_inventory().clear() end)
  elseif kind == "lab" then
    step(function() e.insert { name = "automation-science-pack", count = 10 } end)
    step(ensure_research)
  elseif kind == "mining-drill" then
    -- An electric drill refuses coal, which is fine.
    step(function() e.insert { name = "coal", count = 5 } end)
  elseif kind == "boiler" then
    step(function() e.insert { name = "coal", count = 5 } end)
    step(function()
      e.clear_fluid_inside()
      e.insert_fluid { name = "water", amount = 200 }
    end)
  elseif kind == "generator" then
    step(function() e.insert_fluid { name = "steam", amount = 200, temperature = 165 } end)
  end
end

-- Keeps the logistics scene's chests stocked: filled ones topped up to their count, emptied ones
-- cleared. Does nothing before the scene.
local function keep_logistics()
  if not storage.logistics then return end
  for _, f in ipairs(storage.logistics.fill) do
    step(function()
      if f.entity.valid then
        local missing = f.count - f.entity.get_item_count(f.item)
        if missing > 0 then f.entity.insert { name = f.item, count = missing } end
      end
    end)
  end
  for _, e in ipairs(storage.logistics.empty) do
    step(function()
      if e.valid then e.clear_items_inside() end
    end)
  end
end

-- Runs every second (60 ticks) over the machines and the logistics chests the scene remembered.
-- Does nothing before a scene.
local function keep_working()
  keep_logistics()
  if not storage.machines then return end
  for _, e in pairs(storage.machines) do
    if e.valid then keep_one(e) end
  end
end

script.on_nth_tick(60, keep_working)

-- Machines in three rows. Row A (top two rows) is powered and kept working; row B is idle. Each row
-- has one of every kind in it, with a beacon and modules, ore and chests for the drills, and a steam
-- engine on a network of its own to the east. 3x3 entities go at (x + 0.5, y + 0.5) and 2x2 at (x, y).
local function machines_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 26, cy - 16 }, { cx + 40, cy + 12 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 16, cy + 11 do
    for x = cx - 26, cx + 39 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local placed, failed = 0, {}
  local function put(name, px, py, direction)
    local e = surface.create_entity { name = name, position = { px, py }, direction = direction, force = "player" }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  -- The entities the scene keeps working, and the steam engine.
  local machines = {}
  local function track(e)
    if e then machines[#machines + 1] = e end
    return e
  end
  -- Ore on the tiles x0..x1, y0..y1 (inclusive), as tile corners.
  local function ore(x0, y0, x1, y1)
    for x = x0, x1 do
      for y = y0, y1 do
        surface.create_entity { name = "iron-ore", position = { x + 0.5, y + 0.5 }, amount = 100000 }
      end
    end
  end
  -- An infinity chest that removes what the drill drops, at the drill's drop position.
  local function chest_at_drop(drill)
    if not drill then return end
    local chest = put("infinity-chest", drill.drop_position.x, drill.drop_position.y)
    if chest then chest.remove_unfiltered_items = true end
  end
  local function speed_modules(e)
    if e then e.get_module_inventory().insert { name = "speed-module", count = 2 } end
  end
  local function recipe(e)
    if e then e.set_recipe("iron-gear-wheel") end
  end

  -- Power: a source that never runs dry, and two substations to carry it to row A.
  local source = put("electric-energy-interface", cx - 20, cy - 6)
  if source then
    source.power_production = 1e9
    source.electric_buffer_size = 1e9
  end
  put("substation", cx - 12, cy - 6)
  put("substation", cx + 4, cy - 6)

  local xs = { cx - 18, cx - 12, cx - 6, cx, cx + 6, cx + 12 }

  -- Row A1: assemblers (one with modules, one with a beacon), furnaces.
  local a1 = cy - 10
  local asm1 = track(put("assembling-machine-1", xs[1] + 0.5, a1 + 0.5))
  local asm2 = track(put("assembling-machine-2", xs[2] + 0.5, a1 + 0.5))
  local asm3 = track(put("assembling-machine-3", xs[3] + 0.5, a1 + 0.5))
  local beacon = put("beacon", xs[3] + 0.5, a1 - 3 + 0.5)
  track(put("stone-furnace", xs[4], a1))
  track(put("steel-furnace", xs[5], a1))
  track(put("electric-furnace", xs[6] + 0.5, a1 + 0.5))
  recipe(asm1)
  recipe(asm2)
  recipe(asm3)
  speed_modules(asm2)
  speed_modules(asm3)
  speed_modules(beacon)
  -- The same two assemblers without modules or beacon, to compare animation speeds, on a
  -- substation of their own that stays clear of the steam engine's network.
  put("substation", cx + 16, cy - 14)
  recipe(track(put("assembling-machine-2", cx + 16.5, a1 + 0.5)))
  recipe(track(put("assembling-machine-3", cx + 20.5, a1 + 0.5)))

  -- Row A2: lab, drills (with ore and chests), accumulator, radar, boiler.
  local a2 = cy - 2
  track(put("lab", xs[1] + 0.5, a2 + 0.5))
  ore(xs[2] - 2, a2 - 2, xs[2] + 2, a2 + 2)
  local edrill = track(put("electric-mining-drill", xs[2] + 0.5, a2 + 0.5, defines.direction.south))
  chest_at_drop(edrill)
  ore(xs[3] - 1, a2 - 1, xs[3], a2)
  local bdrill = track(put("burner-mining-drill", xs[3], a2, defines.direction.south))
  chest_at_drop(bdrill)
  track(put("accumulator", xs[4], a2))
  track(put("radar", xs[5] + 0.5, a2 + 0.5))
  track(put("boiler", xs[6] + 0.5, a2, defines.direction.north))

  -- Row B, idle: nothing inserted and no power reaches it.
  local b = cy + 8
  put("assembling-machine-1", xs[1] + 0.5, b + 0.5)
  put("assembling-machine-2", xs[2] + 0.5, b + 0.5)
  put("stone-furnace", xs[3], b)
  put("electric-furnace", xs[4] + 0.5, b + 0.5)
  put("lab", xs[5] + 0.5, b + 0.5)
  put("electric-mining-drill", xs[6] + 0.5, b + 0.5)

  -- The steam engine on a network of its own: a pole and a load, so the engine runs.
  track(put("steam-engine", cx + 30.5, cy - 1.5, defines.direction.north))
  put("small-electric-pole", cx + 33.5, cy - 1.5)
  local load = put("electric-energy-interface", cx + 35, cy - 2)
  if load then
    load.power_production = 0
    load.power_usage = 15000
    load.electric_buffer_size = 1e6
  end

  storage.machines = machines
  step(ensure_research)
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- Directions an inserter may face, tried in turn: it faces where it drops, so the first one that
-- puts its pickup on the wanted side is kept.
local INSERTER_FACINGS = {
  defines.direction.north, defines.direction.south, defines.direction.east, defines.direction.west,
}

-- Belts with items on them, fed and emptied by inserters: a main line with an underground pair and
-- a splitter, a side-load, a loop and a turn. Tiles are given as their top-left corner, and the
-- centre is made here; the substations are 2x2 and go on a corner. The chests that are filled are
-- stocked by keep_logistics, and the ones that take items away are cleared.
local function logistics_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local east, south, west, north = defines.direction.east, defines.direction.south, defines.direction.west,
    defines.direction.north
  local area = { { cx - 20, cy - 12 }, { cx + 20, cy + 12 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 12, cy + 12 do
    for x = cx - 20, cx + 20 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)

  local placed, failed = 0, {}
  local function put(name, px, py, direction, kind)
    local e = surface.create_entity {
      name = name, position = { px, py }, direction = direction, force = "player", type = kind,
    }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  -- An entity on tile (x, y).
  local function tile(name, x, y, direction, kind)
    return put(name, x + 0.5, y + 0.5, direction, kind)
  end
  -- Tiles from (x0, y0) to (x1, y1), in a straight line, all facing the same way.
  local function line(name, x0, y0, x1, y1, direction)
    local dx = x1 == x0 and 0 or (x1 > x0 and 1 or -1)
    local dy = y1 == y0 and 0 or (y1 > y0 and 1 or -1)
    local x, y = x0, y0
    while true do
      tile(name, x, y, direction)
      if x == x1 and y == y1 then break end
      x, y = x + dx, y + dy
    end
  end
  -- An inserter on tile (x, y) that picks up from the offset (dx, dy) from it.
  local function inserter(name, x, y, dx, dy)
    for _, direction in ipairs(INSERTER_FACINGS) do
      local e = surface.create_entity {
        name = name, position = { x + 0.5, y + 0.5 }, direction = direction, force = "player",
      }
      if e then
        local p, c = e.pickup_position, e.position
        if (p.x - c.x) * dx + (p.y - c.y) * dy > 0 then
          placed = placed + 1
          return e
        end
        e.destroy()
      end
    end
    failed[#failed + 1] = name
    return nil
  end

  -- The chests the scene fills (with a count of each item) and the ones it empties.
  local fill, empty = {}, {}
  local function chest(x, y, stock)
    local e = tile("iron-chest", x, y)
    if not e then return end
    for _, s in ipairs(stock) do
      e.insert { name = s[1], count = s[2] }
      fill[#fill + 1] = { entity = e, item = s[1], count = s[2] }
    end
  end
  local function sink(x, y)
    local e = tile("wooden-chest", x, y)
    if e then empty[#empty + 1] = e end
  end

  -- Power: a source that never runs dry, and substations to carry it to every inserter and belt.
  local source = put("electric-energy-interface", cx - 18, cy - 10)
  if source then
    source.power_production = 1e9
    source.electric_buffer_size = 1e9
  end
  put("substation", cx - 10, cy - 6)
  put("substation", cx + 7, cy - 4)
  put("substation", cx - 10, cy + 10)
  put("substation", cx + 8, cy + 6)

  -- Main line: a chest and inserter feed it from the north, then an underground pair and a splitter.
  chest(cx - 16, cy - 10, { { "iron-plate", 3200 } })
  inserter("inserter", cx - 16, cy - 9, 0, -1)
  line("transport-belt", cx - 16, cy - 8, cx - 9, cy - 8, east)
  tile("underground-belt", cx - 8, cy - 8, east, "input")
  tile("underground-belt", cx - 5, cy - 8, east, "output")
  line("transport-belt", cx - 4, cy - 8, cx - 1, cy - 8, east)
  put("splitter", cx + 0.5, cy - 7, east)
  -- Both outputs of the splitter, each ending in an inserter that empties it.
  line("transport-belt", cx + 1, cy - 8, cx + 10, cy - 8, east)
  line("transport-belt", cx + 1, cy - 7, cx + 10, cy - 7, east)
  for _, y in ipairs { cy - 8, cy - 7 } do
    inserter("fast-inserter", cx + 11, y, -1, 0)
    sink(cx + 12, y)
  end

  -- Side-load: copper from the north onto the side of the main line.
  chest(cx - 3, cy - 12, { { "copper-plate", 3200 } })
  inserter("inserter", cx - 3, cy - 11, 0, -1)
  line("transport-belt", cx - 3, cy - 10, cx - 3, cy - 9, south)

  -- A loop, clockwise. Each corner takes the direction of the side it starts.
  line("fast-transport-belt", cx - 12, cy + 2, cx - 3, cy + 2, east)
  line("fast-transport-belt", cx - 2, cy + 2, cx - 2, cy + 5, south)
  line("fast-transport-belt", cx - 2, cy + 6, cx - 11, cy + 6, west)
  line("fast-transport-belt", cx - 12, cy + 6, cx - 12, cy + 3, north)
  chest(cx - 7, cy - 2, { { "iron-gear-wheel", 1600 }, { "coal", 800 } })
  inserter("long-handed-inserter", cx - 7, cy, 0, -1)
  inserter("bulk-inserter", cx - 7, cy + 7, 0, -1)
  sink(cx - 7, cy + 8)

  -- A turn on its own: east, then south.
  line("transport-belt", cx + 2, cy + 4, cx + 5, cy + 4, east)
  line("transport-belt", cx + 6, cy + 4, cx + 6, cy + 8, south)
  chest(cx + 2, cy + 2, { { "iron-plate", 3200 } })
  inserter("inserter", cx + 2, cy + 3, 0, -1)
  inserter("inserter", cx + 6, cy + 9, 0, -1)
  sink(cx + 6, cy + 10)

  storage.logistics = { fill = fill, empty = empty }
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- A grid of about 560 plain inserters, for measuring the bridge's inserter cost. Bands of three rows:
-- a belt row, an inserter row and a chest row. Each belt is fed by a loader on an infinity chest that
-- never runs dry, so the belts stay full, and each inserter picks from its belt into a chest that
-- deletes what it gets, so nearly every inserter is working at any time. The inserters get the
-- capacity research. Tiles are given as their top-left corner, as in logistics_scene.
local function inserter_stress_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local east = defines.direction.east
  -- Segments of SEG columns, NSEG of them in a band, and BANDS bands.
  local SEG, NSEG, BANDS = 7, 8, 14
  local x0, y0 = cx - 28, cy - 21
  local area = { { cx - 34, cy - 30 }, { cx + 32, cy + 30 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = area[1][2], area[2][2] do
    for x = area[1][1], area[2][1] do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  -- Plain inserters get a stack from the capacity research. ensure_research does not grant it.
  for name, t in pairs(game.forces.player.technologies) do
    if name:find("^inserter%-capacity%-bonus") then t.researched = true end
  end

  local placed, failed = 0, {}
  local function put(name, px, py, direction, kind)
    local e = surface.create_entity {
      name = name, position = { px, py }, direction = direction, force = "player", type = kind,
    }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  -- An entity on tile (x, y).
  local function tile(name, x, y, direction, kind)
    return put(name, x + 0.5, y + 0.5, direction, kind)
  end
  -- Tiles from (x0, y0) to (x1, y1), in a straight line, all facing the same way.
  local function line(name, x0, y0, x1, y1, direction)
    local dx = x1 == x0 and 0 or (x1 > x0 and 1 or -1)
    local dy = y1 == y0 and 0 or (y1 > y0 and 1 or -1)
    local x, y = x0, y0
    while true do
      tile(name, x, y, direction)
      if x == x1 and y == y1 then break end
      x, y = x + dx, y + dy
    end
  end
  -- An inserter on tile (x, y) that picks up from the offset (dx, dy) from it.
  local function inserter(name, x, y, dx, dy)
    for _, direction in ipairs(INSERTER_FACINGS) do
      local e = surface.create_entity {
        name = name, position = { x + 0.5, y + 0.5 }, direction = direction, force = "player",
      }
      if e then
        local p, c = e.pickup_position, e.position
        if (p.x - c.x) * dx + (p.y - c.y) * dy > 0 then
          placed = placed + 1
          return e
        end
        e.destroy()
      end
    end
    failed[#failed + 1] = name
    return nil
  end

  -- An infinity chest that keeps a full stack of iron plates in it.
  local function source(x, y)
    local e = tile("infinity-chest", x, y)
    if e then e.set_infinity_container_filter(1, { name = "iron-plate", count = 100, mode = "exactly" }) end
  end
  -- An infinity chest that deletes whatever goes in.
  local function sink(x, y)
    local e = tile("infinity-chest", x, y)
    if e then e.remove_unfiltered_items = true end
  end

  -- Each band: a belt row at yb, its inserter row at yb + 1 and its chest row at yb + 2. A segment
  -- from xs has a source chest and a loader on the belt row, then five belts east (the last one runs
  -- into the next segment's source, so the belt backs up full). On the inserter row a pole, then five
  -- inserters picking from the belt and dropping south into five sinks.
  for b = 0, BANDS - 1 do
    local yb = y0 + 3 * b
    for s = 0, NSEG - 1 do
      local xs = x0 + SEG * s
      source(xs, yb)
      tile("loader-1x1", xs + 1, yb, east, "output")
      line("transport-belt", xs + 2, yb, xs + 6, yb, east)
      tile("medium-electric-pole", xs, yb + 1)
      for x = xs + 2, xs + 6 do
        inserter("inserter", x, yb + 1, 0, -1)
        sink(x, yb + 2)
      end
    end
    -- The end pole covers the last segment's inserters at offsets 4 to 6.
    tile("medium-electric-pole", x0 + SEG * NSEG, yb + 1)
  end

  -- Power: a source that never runs dry, and a pole that wires to the first band's first pole.
  local energy = put("electric-energy-interface", x0 - 4.0, y0 + 2.0)
  if energy then
    energy.power_production = 1e9
    energy.electric_buffer_size = 1e9
  end
  tile("medium-electric-pole", x0 - 2, y0 + 1)
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- Splitters fed and emptied by loaders on infinity chests, one row each, all flowing east. Top: an
-- output priority on the left (north) output, so the right one stays empty. Middle: the right (south)
-- output ends in nothing, so it backs up and everything goes left. Bottom: both inputs saturated, both
-- outputs taken away. The sources are loaders on chests that never run dry, so every input is full.
local function splitters_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local east = defines.direction.east
  local area = { { cx - 14, cy - 10 }, { cx + 14, cy + 10 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 10, cy + 10 do
    for x = cx - 14, cx + 14 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)

  local placed, failed = 0, {}
  local function tile(name, x, y, direction, kind)
    local e = surface.create_entity {
      name = name, position = { x + 0.5, y + 0.5 }, direction = direction, force = "player", type = kind,
    }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  -- A 1x1 loader on tile (x, y) moving items east: "output" takes from the chest on its west and puts
  -- them on the belt east of it, "input" takes from the belt west of it into the chest on its east.
  local function loader(x, y, kind)
    return tile("loader-1x1", x, y, east, kind)
  end
  -- An infinity chest that keeps a full stack of iron plates in it.
  local function source(x, y)
    local e = tile("infinity-chest", x, y)
    if e then e.set_infinity_container_filter(1, { name = "iron-plate", count = 100, mode = "exactly" }) end
  end
  -- An infinity chest that deletes whatever goes in.
  local function sink(x, y)
    local e = tile("infinity-chest", x, y)
    if e then e.remove_unfiltered_items = true end
  end
  local function belt(x0, x1, y)
    for x = x0, x1 do tile("transport-belt", x, y, east) end
  end
  -- A source on row y (and also on row y + 1 when both), belts to a splitter whose top tile is at
  -- (sx, y), and output belts on rows y and y + 1 from sx + 1 to x1.
  local function row(y, both)
    local x0, sx = cx - 12, cx - 4
    for _, r in ipairs(both and { y, y + 1 } or { y }) do
      source(x0, r)
      loader(x0 + 1, r, "output")
      belt(x0 + 2, sx - 1, r)
    end
    local s = surface.create_entity {
      name = "splitter", position = { sx + 0.5, y + 1 }, direction = east, force = "player",
    }
    if s then placed = placed + 1 else failed[#failed + 1] = "splitter" end
    return s
  end
  -- Ends the output on row y at x1: a loader into a sink chest.
  local function drain(x1, y)
    belt(cx - 3, x1, y)
    sink(x1 + 2, y)
    loader(x1 + 1, y, "input")
  end

  local top = row(cy - 7, false)
  if top then top.splitter_output_priority = "left" end
  drain(cx + 9, cy - 7)
  drain(cx + 9, cy - 6)

  row(cy - 1, false)
  drain(cx + 9, cy - 1)
  belt(cx - 3, cx + 6, cy)

  row(cy + 5, true)
  drain(cx + 9, cy + 5)
  drain(cx + 9, cy + 6)

  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- Ghosts on grass beside the same things, real (the ghost look is fitted to these): a belt row with a
-- turn, an inserter, a wooden chest, an assembling machine 2, a splitter and an underground pair. The
-- ghosts are the top row, the real ones the bottom. "ghosts-bare" is the same without the ghosts, to
-- capture the ground under them.
local function ghosts_scene(msg, surface, with_ghosts)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 10 }, { cx + 28, cy + 10 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 10, cy + 10 do
    for x = cx - 2, cx + 28 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local placed, failed = 0, {}
  local D = defines.direction
  local function put(ghost, name, x, y, direction, kind)
    local e
    if ghost then
      e = surface.create_entity {
        name = "entity-ghost", inner_name = name, position = { x, y }, direction = direction,
        force = "player", type = kind,
      }
    else
      e = surface.create_entity { name = name, position = { x, y }, direction = direction, force = "player", type = kind }
    end
    if e then placed = placed + 1 else failed[#failed + 1] = name end
  end
  local function things(ghost, y)
    -- Tile (x, y) has its centre at x + 0.5, y + 0.5.
    for i = 0, 3 do put(ghost, "transport-belt", cx + i + 0.5, y + 0.5, D.east) end
    put(ghost, "transport-belt", cx + 4.5, y + 0.5, D.south)
    put(ghost, "transport-belt", cx + 4.5, y + 1.5, D.south)
    put(ghost, "transport-belt", cx + 4.5, y + 2.5, D.east)
    put(ghost, "transport-belt", cx + 5.5, y + 2.5, D.east)
    put(ghost, "inserter", cx + 8.5, y + 0.5, D.north)
    put(ghost, "wooden-chest", cx + 10.5, y + 0.5)
    put(ghost, "assembling-machine-2", cx + 13.5, y + 1.5)
    put(ghost, "splitter", cx + 17.5, y + 1.0, D.east)
    put(ghost, "underground-belt", cx + 20.5, y + 0.5, D.east, "input")
    put(ghost, "underground-belt", cx + 24.5, y + 0.5, D.east, "output")
  end
  if with_ghosts then things(true, cy - 6) end
  things(false, cy + 2)
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- Four lone pipes to ground facing north, east, south and west, as ghosts (row cy - 2) and real (row
-- cy + 2), to see the pipe cover on each one's open side.
local function pipe_ends_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 6 }, { cx + 16, cy + 6 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 6, cy + 6 do
    for x = cx - 2, cx + 16 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local placed, failed = 0, {}
  local D = defines.direction
  local dirs = { D.north, D.east, D.south, D.west }
  for row = 0, 1 do
    local ghost = row == 0
    local y = (ghost and cy - 2 or cy + 2) + 0.5
    for i = 0, 3 do
      local x = cx + 0.5 + 4 * i
      local e
      if ghost then
        e = surface.create_entity {
          name = "entity-ghost", inner_name = "pipe-to-ground", position = { x, y }, direction = dirs[i + 1],
          force = "player",
        }
      else
        e = surface.create_entity {
          name = "pipe-to-ground", position = { x, y }, direction = dirs[i + 1], force = "player",
        }
      end
      if e then placed = placed + 1 else failed[#failed + 1] = "pipe-to-ground" end
    end
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- What the game says of an entity's (or a ghost's) pipe connections: how many fluid storages it has, and each
-- connection as its type, where it leads from the entity and what it is joined to; or the error.
local function connections_of(e)
  local ok, n = pcall(function() return e.fluids_count end)
  if not ok then return { error = tostring(n) } end
  local out = { fluids = n, list = {} }
  for i = 1, n do
    local okc, conns = pcall(function() return e.get_fluid_box_pipe_connections(i) end)
    if not okc then return { fluids = n, error = tostring(conns) } end
    for _, c in pairs(conns or {}) do
      out.list[#out.list + 1] = {
        type = c.connection_type, x = c.target_position.x - e.position.x, y = c.target_position.y - e.position.y,
        joined = c.target ~= nil,
      }
    end
  end
  return out
end

-- Ghosts of fluid entities on grass. Row cy: a pipe-to-ground facing north with, on its open side, a ghost
-- pipe-to-ground, a real pipe, a ghost pipe, and a ghost pipe beside a real pipe-to-ground. Row cy + 5: lone ghosts of
-- a pump, a storage tank, a boiler and a chemical plant. Row cy + 10: the same, real.
local function pipe_joins_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 4 }, { cx + 19, cy + 13 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 4, cy + 12 do
    for x = cx - 2, cx + 18 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local D = defines.direction
  local made, failed = {}, {}
  local function put(name, x, y, dir, ghost)
    local at = { cx + x + 0.5, cy + y + 0.5 }
    local e
    if ghost then
      e = surface.create_entity { name = "entity-ghost", inner_name = name, position = at, direction = dir, force = "player" }
    else
      e = surface.create_entity { name = name, position = at, direction = dir, force = "player" }
    end
    if e then made[#made + 1] = { e = e, name = name, ghost = ghost } else failed[#failed + 1] = name end
  end
  put("pipe-to-ground", 0, 0, D.north, true)
  put("pipe-to-ground", 0, -1, D.south, true)
  put("pipe-to-ground", 4, 0, D.north, true)
  put("pipe", 4, -1, D.north, false)
  put("pipe-to-ground", 8, 0, D.north, true)
  put("pipe", 8, -1, D.north, true)
  put("pipe-to-ground", 12, 0, D.north, false)
  put("pipe", 12, -1, D.north, true)
  for row = 0, 1 do
    local y = 5 + 5 * row
    put("pump", 0, y, D.north, row == 0)
    put("storage-tank", 4, y, D.north, row == 0)
    put("boiler", 9, y, D.north, row == 0)
    put("chemical-plant", 14, y, D.north, row == 0)
  end
  local ends = {}
  for _, m in ipairs(made) do
    local c = connections_of(m.e)
    c.name, c.ghost, c.x, c.y = m.name, m.ghost, m.e.position.x - cx, m.e.position.y - cy
    ends[#ends + 1] = c
  end
  return { t = "scene_done", id = msg.id, placed = #made, failed = failed, ends = ends }
end

-- Which neighbours the game says a wall or gate, or an entity with a heat buffer, is joined to (also a ghost's): each
-- as its name, whether it's a ghost, and its offset; for walls the side too. Or the error.
local function shape_neighbours(e, key)
  local ok, list = pcall(function() return e[key] end)
  if not ok then return { error = tostring(list) } end
  local out = {}
  for side, n in pairs(list or {}) do
    out[#out + 1] = {
      side = tostring(side), name = n.name, x = n.position.x - e.position.x, y = n.position.y - e.position.y,
    }
  end
  return out
end

-- Things whose picture follows from their neighbours, on grass. Row cy: walls with gates across and down, a block of
-- walls, and walls beside ghost walls; below those, walls at a gate's flat side. Rows cy + 4 to cy + 10: heat pipes at
-- a reactor and a heat exchanger, and beside ghost heat pipes. Row cy + 12: pipe runs between pipes-to-ground, one
-- starting a tile later than the other, and at a storage tank; ghost pipes above it.
local function joined_shapes_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 3 }, { cx + 24, cy + 17 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 3, cy + 16 do
    for x = cx - 2, cx + 23 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local D = defines.direction
  local made, failed = {}, {}
  local function put(name, x, y, dir, ghost)
    local spec = { name = name, position = { cx + x + 0.5, cy + y + 0.5 }, direction = dir, force = "player" }
    if ghost then spec.name, spec.inner_name = "entity-ghost", name end
    local e = surface.create_entity(spec)
    if e then made[#made + 1] = { e = e, name = name, ghost = ghost } else failed[#failed + 1] = name end
  end
  for _, x in ipairs { 0, 1, 4, 5 } do put("stone-wall", x, 0) end
  for _, x in ipairs { 2, 3 } do put("gate", x, 0, D.east) end
  for _, y in ipairs { 0, 3 } do put("stone-wall", 8, y) end
  for _, y in ipairs { 1, 2 } do put("gate", 8, y, D.north) end
  for x = 11, 13 do for y = 0, 2 do put("stone-wall", x, y) end end
  put("stone-wall", 16, 0)
  put("stone-wall", 17, 0, nil, true)
  put("stone-wall", 19, 0, nil, true)
  put("stone-wall", 20, 0, nil, true)
  put("gate", 21, 0, D.east, true)
  put("gate", 17, 4, D.north)
  put("stone-wall", 18, 4)
  put("stone-wall", 20, 4, nil, true)
  put("gate", 21, 4, D.north, true)
  put("nuclear-reactor", 2, 7)
  for _, x in ipairs { 2, 3 } do put("heat-pipe", x, 4) end
  put("heat-pipe", 5, 6)
  put("heat-exchanger", 9, 7, D.north)
  for _, y in ipairs { 9, 10 } do put("heat-pipe", 9, y) end
  put("heat-pipe", 12, 5)
  put("heat-pipe", 13, 5, nil, true)
  put("heat-pipe", 12, 8, nil, true)
  put("heat-pipe", 13, 8, nil, true)
  for _, x0 in ipairs { 0, 7 } do
    put("pipe-to-ground", x0, 12, D.east)
    for x = x0 + 1, x0 + 4 do put("pipe", x, 12) end
    put("pipe-to-ground", x0 + 5, 12, D.west)
  end
  put("storage-tank", 16, 13, D.north)
  for x = 18, 21 do put("pipe", x, 14) end
  for y = 8, 11 do put("pipe", 15, y) end
  for x = 19, 21 do put("pipe", x, 9, nil, true) end
  put("pipe", 22, 9)
  local ends = {}
  for _, m in ipairs(made) do
    local t = m.ghost and m.e.ghost_type or m.e.type
    local c = { name = m.name, ghost = m.ghost, x = m.e.position.x - cx, y = m.e.position.y - cy }
    if t == "wall" or t == "gate" then
      c.wall = shape_neighbours(m.e, "wall_neighbours")
    elseif t == "heat-pipe" or t == "reactor" or m.name == "heat-exchanger" then
      c.heat = shape_neighbours(m.e, "heat_neighbours")
    else
      c.pipes = connections_of(m.e)
    end
    ends[#ends + 1] = c
  end
  return { t = "scene_done", id = msg.id, placed = #made, failed = failed, ends = ends }
end

local CLIFF_WAYS = {
  "north-to-south", "west-to-east", "east-to-west", "south-to-north", "west-to-north", "north-to-east",
  "east-to-south", "south-to-west", "west-to-south", "north-to-west", "east-to-north", "south-to-east",
  "west-to-none", "none-to-east", "east-to-none", "none-to-west", "north-to-none", "none-to-south",
  "south-to-none", "none-to-north",
}

-- Every cliff piece on its own, on grass: eight of each in a row, 8 tiles apart, in two blocks of ten rows. The
-- reply's `ends` lists each with its orientation (`way`).
local function cliffs_scene(msg, surface)
  local cx, cy = 4 * math.floor((tonumber(msg.x) or 0) / 4), 4 * math.floor((tonumber(msg.y) or 0) / 4)
  local area = { { cx - 4, cy - 4 }, { cx + 132, cy + 84 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.valid and e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 4, cy + 83 do
    for x = cx - 4, cx + 131 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local placed, failed, ends = 0, {}, {}
  for i, way in ipairs(CLIFF_WAYS) do
    local block, row = math.floor((i - 1) / 10), (i - 1) % 10
    for col = 0, 7 do
      local e = surface.create_entity {
        name = "cliff", position = { cx + 64 * block + 8 * col + 2, cy + 8 * row + 2.5 }, cliff_orientation = way,
      }
      if e then
        placed = placed + 1
        ends[#ends + 1] = { name = "cliff", x = e.position.x, y = e.position.y, way = e.cliff_orientation,
          variation = select(2, pcall(function() return e.graphics_variation end)) }
      else
        failed[#failed + 1] = way
      end
    end
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed, ends = ends }
end

-- Gates held open, on grass: one across and one down, each between two walls, and the same two closed 7 tiles further
-- east. The game opens them within 15 ticks.
local function open_gates_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 3 }, { cx + 16, cy + 7 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 3, cy + 6 do
    for x = cx - 2, cx + 15 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local D = defines.direction
  local placed, failed = 0, {}
  local function put(name, x, y, dir)
    local e = surface.create_entity {
      name = name, position = { cx + x + 0.5, cy + y + 0.5 }, direction = dir, force = "player",
    }
    if e then placed = placed + 1 else failed[#failed + 1] = name end
    return e
  end
  for i = 0, 1 do
    local x = 7 * i
    put("stone-wall", x, 0)
    put("stone-wall", x + 2, 0)
    put("stone-wall", x + 4, 0)
    put("stone-wall", x + 4, 2)
    for _, gate in ipairs { put("gate", x + 1, 0, D.east), put("gate", x + 4, 1, D.north) } do
      if i == 0 then gate.request_to_open("player", 1000000) end
    end
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- Belts for measuring the held-item preview (held items face north). Row cy + 0.5: a lone north belt
-- (cx + 0.5), two north belts side by side (cx + 4.5, cx + 5.5) for a splitter held over both, another
-- lone north belt (cx + 8.5), and an east belt (cx + 11.5) for an inserter held over a belt. Row cy + 3.5:
-- north ghost belts, lone and a pair, for the same cases as ghosts.
local function preview_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 2, cy - 4 }, { cx + 14, cy + 6 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 4, cy + 6 do
    for x = cx - 2, cx + 14 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  local D = defines.direction
  local spots = {
    { real = true, x = 0.5, y = 0.5, d = D.north },
    { real = true, x = 4.5, y = 0.5, d = D.north },
    { real = true, x = 5.5, y = 0.5, d = D.north },
    { real = true, x = 8.5, y = 0.5, d = D.north },
    { real = true, x = 11.5, y = 0.5, d = D.east },
    { real = false, x = 0.5, y = 3.5, d = D.north },
    { real = false, x = 4.5, y = 3.5, d = D.north },
    { real = false, x = 5.5, y = 3.5, d = D.north },
  }
  local placed, failed = 0, {}
  for _, s in ipairs(spots) do
    local pos = { cx + s.x, cy + s.y }
    local e
    if s.real then
      e = surface.create_entity { name = "transport-belt", position = pos, direction = s.d, force = "player" }
    else
      e = surface.create_entity {
        name = "entity-ghost", inner_name = "transport-belt", position = pos, direction = s.d, force = "player",
      }
    end
    if e then placed = placed + 1 else failed[#failed + 1] = "transport-belt" end
  end
  return { t = "scene_done", id = msg.id, placed = placed, failed = failed }
end

-- The layouts of placed belts, undergrounds and splitters for the fast-replace table. Each takes the
-- placed direction and returns its entities, positioned relative to the table's centre.
local FR_LAYOUT_NAMES = { "belt", "belt-pair", "underground-input", "underground-output", "splitter" }
local FR_LAYOUTS = {
  belt = function(pd)
    return { { name = "transport-belt", position = { 0.5, 0.5 }, direction = pd } }
  end,
  ["belt-pair"] = function(pd)
    local second = (pd == defines.direction.north or pd == defines.direction.south) and { 1.5, 0.5 } or { 0.5, 1.5 }
    return {
      { name = "transport-belt", position = { 0.5, 0.5 }, direction = pd },
      { name = "transport-belt", position = second, direction = pd },
    }
  end,
  ["underground-input"] = function(pd)
    return { { name = "underground-belt", position = { 0.5, 0.5 }, direction = pd, type = "input" } }
  end,
  ["underground-output"] = function(pd)
    return { { name = "underground-belt", position = { 0.5, 0.5 }, direction = pd, type = "output" } }
  end,
  splitter = function(pd)
    local at = (pd == defines.direction.north or pd == defines.direction.south) and { 1.0, 0.5 } or { 0.5, 1.0 }
    return { { name = "splitter", position = at, direction = pd } }
  end,
}
-- The held entities: the basic tier and the fast tier, to see whether tiers fast-replace each other.
local FR_HELD = {
  "transport-belt", "underground-belt", "splitter",
  "fast-transport-belt", "fast-underground-belt", "fast-splitter",
}
local FR_DIRS = { defines.direction.north, defines.direction.east, defines.direction.south, defines.direction.west }
local FR_DIR_NAMES = {
  [defines.direction.north] = "north", [defines.direction.east] = "east",
  [defines.direction.south] = "south", [defines.direction.west] = "west",
}

-- A collision box as {left, top, right, bottom} offsets from the centre, turned for east and west.
local function fr_box(name, dir)
  local bb = prototypes.entity[name].collision_box
  local l, t = bb.left_top.x, bb.left_top.y
  local r, b = bb.right_bottom.x, bb.right_bottom.y
  if dir == defines.direction.east or dir == defines.direction.west then
    return { t, l, b, r }
  end
  return { l, t, r, b }
end

-- Whether two boxes ({left, top, right, bottom}) overlap, touching not counting.
local function fr_overlaps(a, b)
  return a[1] < b[3] and b[1] < a[3] and a[2] < b[4] and b[2] < a[4]
end

-- Whether a held entity may sit at the half-tile spot (hx, hy) (in half tiles from the centre). A 1x1
-- entity needs both centre offsets to end in .5, a splitter across the belt needs the offset along
-- its width whole and the other ending in .5.
local function fr_spot_fits(held, hd, hx, hy)
  if prototypes.entity[held].type == "splitter" then
    if hd == defines.direction.north or hd == defines.direction.south then
      return hx % 2 == 0 and hy % 2 == 1
    end
    return hx % 2 == 1 and hy % 2 == 0
  end
  return hx % 2 == 1 and hy % 2 == 1
end

-- Whether the held entity at (dx, dy) overlaps the box of any of the layout's entities.
local function fr_touches(entries, held, hd, dx, dy)
  local hb = fr_box(held, hd)
  local hbox = { dx + hb[1], dy + hb[2], dx + hb[3], dy + hb[4] }
  for _, en in ipairs(entries) do
    local pb = fr_box(en.name, en.direction)
    local px, py = en.position[1], en.position[2]
    if fr_overlaps(hbox, { px + pb[1], py + pb[2], px + pb[3], py + pb[4] }) then
      return true
    end
  end
  return false
end

-- The game's fast-replace table: for each layout of placed belts, undergrounds and splitters, and each
-- held belt, underground or splitter of either tier over them (facing each way, at each spot that
-- touches them), whether the game fast-replaces there and lets the cursor build. Written to script-output/<msg.path>.
local function fast_replace_table(msg)
  -- A request sent again while the table was being made (capture.py resends every second) gets the
  -- same reply, without running the table again. The run token tells a later run's request apart.
  local last = storage.fast_replace_last
  if last and last.id == msg.id and last.run == msg.run then
    return last.reply
  end

  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local surface = game.surfaces["nauvis"]
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  local area = { { cx - 3, cy - 3 }, { cx + 5, cy + 5 } }
  -- Removes the test entities (not the character) from the area; tiles and decoratives are left alone.
  local function wipe()
    for _, e in pairs(surface.find_entities_filtered { area = area }) do
      if e.type ~= "character" then e.destroy() end
    end
  end
  -- The grass and the clearing also cover the tile the player stands on (x from cx-7).
  local wide = { { cx - 7, cy - 3 }, { cx + 5, cy + 5 } }
  for _, e in pairs(surface.find_entities_filtered { area = wide }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = wide }
  local tiles = {}
  for y = cy - 3, cy + 4 do
    for x = cx - 7, cx + 4 do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
  -- Only after the grass is there, so the player's tile is walkable when they're moved onto it.
  if player.character and not player.teleport({ cx - 5.5, cy + 0.5 }) then
    return { t = "shot_error", id = msg.id, error = "could not move the player next to the table area" }
  end

  -- The direction the game gave the first placed entity of the last build (an underground's exit may
  -- not keep the direction it was created with).
  local placed_actual
  -- Places one layout's entities; false if any of them isn't made.
  local function build(entries)
    wipe()
    placed_actual = nil
    for _, en in ipairs(entries) do
      local e = surface.create_entity {
        name = en.name, position = { cx + en.position[1], cy + en.position[2] },
        direction = en.direction, type = en.type, force = "player",
      }
      if not e then return false end
      placed_actual = placed_actual or e.direction
    end
    return true
  end

  -- Asks the game about one held entity at one spot, both calls guarded.
  local function probe(layout, pd, held, hd, dx, dy)
    local pos = { cx + dx, cy + dy }
    local function try(f)
      local ok, v = pcall(f)
      if ok then return v end
      return "error: " .. tostring(v)
    end
    local fast = try(function()
      return surface.can_fast_replace { name = held, position = pos, direction = hd, force = "player" }
    end)
    local cursor
    local stacked, stack_err = pcall(function() player.cursor_stack.set_stack { name = held, count = 1 } end)
    if stacked then
      cursor = try(function()
        return player.can_build_from_cursor { position = pos, direction = hd }
      end)
    else
      cursor = "error: " .. tostring(stack_err)
    end
    return {
      layout = layout, placed_dir = pd, placed_actual = placed_actual, held = held, held_dir = hd, dx = dx, dy = dy,
      fast_replace = fast, cursor = cursor,
    }
  end

  local rows, failed = {}, {}
  for _, layout in ipairs(FR_LAYOUT_NAMES) do
    for _, pd in ipairs(FR_DIRS) do
      local entries = FR_LAYOUTS[layout](pd)
      local pending, good, failure = {}, true, nil
      for _, held in ipairs(FR_HELD) do
        for _, hd in ipairs(FR_DIRS) do
          for hx = -2, 6 do
            for hy = -2, 6 do
              local dx, dy = hx / 2, hy / 2
              if good and fr_spot_fits(held, hd, hx, hy) and fr_touches(entries, held, hd, dx, dy) then
                local ok, built = pcall(build, entries)
                if ok and built then
                  pending[#pending + 1] = probe(layout, pd, held, hd, dx, dy)
                else
                  good = false
                  failure = ok and "an entity was not created" or tostring(built)
                end
              end
            end
          end
        end
      end
      if good then
        for _, row in ipairs(pending) do rows[#rows + 1] = row end
      else
        failed[#failed + 1] = layout .. " " .. FR_DIR_NAMES[pd] .. ": " .. failure
      end
    end
  end

  player.cursor_stack.clear()
  wipe()
  helpers.write_file(msg.path, helpers.table_to_json(rows), false)
  local reply = { t = "fast_replace_done", id = msg.id, path = msg.path, rows = #rows, failed = failed }
  storage.fast_replace_last = { id = msg.id, run = msg.run, reply = reply }
  return reply
end

-- Things that keep moving: biters walking to and fro between two spots, a car driving a circle and a
-- character walking a square. tick_movers keeps them going.
local DIRS = {
  defines.direction.north, defines.direction.east, defines.direction.south, defines.direction.west,
}

-- Removes the enemies within 200 tiles of (cx, cy), stops new nests and has the enemy and the player leave each
-- other alone, so that no attack disturbs a case.
local function calm_enemies(surface, cx, cy)
  for _, e in pairs(surface.find_entities_filtered { force = "enemy", position = { cx, cy }, radius = 200 }) do
    e.destroy()
  end
  game.map_settings.enemy_expansion.enabled = false
  storage.calmed = true
  game.forces.enemy.set_cease_fire(game.forces.player, true)
  game.forces.player.set_cease_fire(game.forces.enemy, true)
end

-- The map grows while a scene is set up and played, and new chunks come with nests of their own: once a scene
-- has been calmed they lose them too, else a "fight" case is attacked from there.
-- Only what the map makes itself (worms are of type "turret"): the event may come after a setup has placed its targets.
script.on_event(defines.events.on_chunk_generated, function(event)
  if storage.calmed then
    for _, e in pairs(event.surface.find_entities_filtered {
      force = "enemy", area = event.area, type = { "unit", "unit-spawner", "turret" } }) do
      e.destroy()
    end
  end
end)

-- For a setup with "fight": the cease-fires between the player and the enemy are off, and the player's bullet damage
-- and gun speed are back to none (an earlier case may have researched them). Called after calm_enemies.
local function fight_enemies()
  game.forces.enemy.set_cease_fire(game.forces.player, false)
  game.forces.player.set_cease_fire(game.forces.enemy, false)
  game.forces.player.set_ammo_damage_modifier("bullet", 0)
  game.forces.player.set_gun_speed_modifier("bullet", 0)
  game.forces.player.set_ammo_damage_modifier("grenade", 0)
end

-- The force the biters are on. It leaves the player and the enemy alone, and they it.
local function critters_force()
  local critters = game.forces["capture-critters"] or game.create_force("capture-critters")
  for _, name in ipairs { "player", "enemy" } do
    critters.set_cease_fire(game.forces[name], true)
    game.forces[name].set_cease_fire(critters, true)
  end
  critters.set_friend(game.forces.player, true)
  game.forces.player.set_friend(critters, true)
  return critters
end

local function movers_scene(msg, surface)
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local area = { { cx - 20, cy - 15 }, { cx + 19, cy + 14 } }
  -- The character made by an earlier scene is not a player's, so the clear below would keep it.
  -- An earlier run's movers, wherever they went (the clear below only reaches the area, and keeps characters).
  local old = storage.movers
  if old then
    for _, b in ipairs(old.biters or {}) do
      if b.e.valid then b.e.destroy() end
    end
    for _, e in ipairs { old.car, old.character } do
      if e and e.valid then e.destroy() end
    end
  end
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - 15, cy + 14 do
    for x = cx - 20, cx + 19 do
      tiles[#tiles + 1] = { name = "sand-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)

  -- The map's own biters, nests and worms nearby would attack the character and the car: gone, and
  -- the enemy at peace with the player for the scene.
  calm_enemies(surface, cx, cy)
  local critters = critters_force()
  local biters = {}
  local function biter(name, x, y)
    local e = surface.create_entity { name = name, position = { x, y }, force = critters }
    if e then
      biters[#biters + 1] = { e = e, a = { x = x, y = y }, b = { x = x + 14, y = y }, to_b = true }
    end
  end
  for i = 0, 3 do
    biter("small-biter", cx - 12 + 3 * i, cy - 8)
  end
  biter("medium-biter", cx - 12, cy - 4)
  biter("medium-biter", cx - 6, cy - 4)

  local car = surface.create_entity { name = "car", position = { cx + 6, cy + 6 }, force = "player" }
  if car then
    car.get_fuel_inventory().insert { name = "coal", count = 50 }
  end
  local character = surface.create_entity { name = "character", position = { cx - 10, cy + 6 }, force = "player" }

  storage.movers = { biters = biters, car = car, character = character, start = game.tick }
  return { t = "scene_done", id = msg.id }
end

-- Called every tick while the movers scene is up. Biters get a new walk every 300 ticks, the car
-- turns and drives, and the character walks, turning every 90 ticks.
local function tick_movers()
  local m = storage.movers
  local t = game.tick - m.start
  if t % 300 == 0 then
    for _, b in ipairs(m.biters) do
      if b.e.valid then
        b.e.commandable.set_command {
          type = defines.command.go_to_location,
          destination = b.to_b and b.b or b.a,
          distraction = defines.distraction.none,
          radius = 1,
        }
        b.to_b = not b.to_b
      end
    end
  end
  local car = m.car
  if car and car.valid then
    -- Kept here: the car stores its orientation too coarsely for a 0.004 step to add up on it.
    m.car_o = ((m.car_o or car.orientation) + 0.004) % 1
    car.speed = 0.15
    car.orientation = m.car_o
  end
  local character = m.character
  if character and character.valid then
    character.walking_state = { walking = true, direction = DIRS[1 + math.floor(t / 90) % 4] }
  end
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
  if msg.name == "machines" then
    return machines_scene(msg, surface)
  end
  if msg.name == "logistics" then
    return logistics_scene(msg, surface)
  end
  if msg.name == "inserter_stress" then
    return inserter_stress_scene(msg, surface)
  end
  if msg.name == "movers" then
    return movers_scene(msg, surface)
  end
  if msg.name == "ghosts" or msg.name == "ghosts-bare" then
    return ghosts_scene(msg, surface, msg.name == "ghosts")
  end
  if msg.name == "pipe-ends" then
    return pipe_ends_scene(msg, surface)
  end
  if msg.name == "joined-shapes" then
    return joined_shapes_scene(msg, surface)
  end
  if msg.name == "cliffs" then
    return cliffs_scene(msg, surface)
  end
  if msg.name == "open-gates" then
    return open_gates_scene(msg, surface)
  end
  if msg.name == "pipe-joins" then
    return pipe_joins_scene(msg, surface)
  end
  if msg.name == "preview" then
    return preview_scene(msg, surface)
  end
  if msg.name == "splitters" then
    return splitters_scene(msg, surface)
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
  -- Where the player really stands, which can differ a little from X,Y.
  return { t = "goto_done", id = msg.id, x = player.position.x, y = player.position.y }
end

-- {"t":"hold","hand":ITEM}: one ITEM in player 1's cursor, kept there (no "hand": cursor cleared).
local function hold(msg)
  local player = game.get_player(1)
  if not (player and player.connected) then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  clear_cursor_at = nil -- a screenshot's pending clear must not empty what is held now
  if msg.hand == nil then
    player.cursor_stack.clear()
    return { t = "hold_done", id = msg.id }
  end
  if not prototypes.item[msg.hand] then
    return { t = "shot_error", id = msg.id, error = "no item " .. tostring(msg.hand) }
  end
  player.cursor_stack.set_stack { name = msg.hand, count = 1 }
  return { t = "hold_done", id = msg.id }
end

-- What {"t":"gui","show":false} hides for a window grab (update_entity_selection: no hover boxes).
local GUI_FIELDS = { "show_controller_gui", "show_minimap", "show_research_info", "show_alert_gui",
  "show_side_menu", "show_quickbar", "show_shortcut_bar", "show_tool_bar", "show_hotkey_suggestions",
  "show_crafting_queue", "show_surface_list", "update_entity_selection" }

-- {"t":"gui","show":BOOL}: shows or hides player 1's GUI. Fields that can't be set are listed in the reply.
local function view_gui(msg)
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  local show = msg.show == true
  local settings = player.game_view_settings
  local missing = {}
  for _, field in ipairs(GUI_FIELDS) do
    if not pcall(function() settings[field] = show end) then
      missing[#missing + 1] = field
    end
  end
  pcall(function() player.game_view_settings = settings end) -- applies it if it was a copy
  return { t = "gui_done", id = msg.id, missing = missing }
end

-- The magenta square a window grab looks for (see "mark" above).
local mark_object = nil
local function mark(msg)
  if mark_object and mark_object.valid then
    mark_object.destroy()
  end
  mark_object = nil
  if msg.x == nil then
    return { t = "mark_done", id = msg.id }
  end
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  local x, y = tonumber(msg.x) or 0, tonumber(msg.y) or 0
  mark_object = rendering.draw_rectangle {
    color = { 1, 0, 1, 1 },
    filled = true,
    left_top = { x - 0.5, y - 0.5 },
    right_bottom = { x + 0.5, y + 0.5 },
    surface = player.surface,
    render_layer = "cursor",
  }
  return { t = "mark_done", id = msg.id }
end

-- {"t":"hands","x","y","r","ticks","path":"capture/hands.csv"}: logs, for `ticks` ticks from the next one,
-- every inserter within r of X,Y: tick, unit, name, direction, position, held_stack_position, status.
local hands_job
local function hands(msg)
  local surface = game.surfaces[msg.surface or "nauvis"]
  local list = surface.find_entities_filtered {
    position = { tonumber(msg.x) or 0, tonumber(msg.y) or 0 }, radius = tonumber(msg.r) or 30, type = "inserter",
  }
  if hands_job then
    log("hands request ignored: a log is already running")
    return { t = "hands_busy", id = msg.id }
  end
  hands_job = { list = list, left = tonumber(msg.ticks) or 600, path = tostring(msg.path or "capture/hands.csv"), rows = {} }
  return { t = "hands_started", id = msg.id, tick = game.tick, count = #list }
end
local function hands_tick()
  local j = hands_job
  if not j then return end
  for _, e in ipairs(j.list) do
    if e.valid then
      local h, p = e.held_stack_position, e.position
      j.rows[#j.rows + 1] = string.format("%d,%d,%s,%d,%.4f,%.4f,%.4f,%.4f,%d", game.tick, e.unit_number, e.name,
        e.direction, p.x, p.y, h.x, h.y, e.status)
    end
  end
  j.left = j.left - 1
  if j.left <= 0 then
    helpers.write_file(j.path, table.concat(j.rows, "\n") .. "\n", false)
    hands_job = nil
  end
end

-- A burst of screenshots on set ticks, to see motion (smoke):
--   {"t":"burst", "id":N, "count":C, "every":K, + the shot fields, "path":"capture/NAME-%d.png"}
-- takes C screenshots, one every K ticks starting now, %d replaced by 0..C-1. The reply is
-- {"t":"burst_queued", "id":N, "tick":T}; the ticks the shots were taken at are in script-output/<dir>/ticks.txt.
local function burst(msg)
  local path = tostring(msg.path or "capture/burst-%d.png")
  if path:find("%.%.") or not path:find("%%d") then
    return { t = "shot_error", id = msg.id, error = "bad path" }
  end
  -- A count below 1, or a burst still running, is ignored (logged, no reply).
  if (tonumber(msg.count) or 1) < 1 then
    log("burst ignored: count " .. tostring(msg.count) .. " is below 1")
    return nil
  end
  if storage.burst then
    log("burst ignored: one is already running")
    return nil
  end
  storage.burst = { msg = msg, left = tonumber(msg.count) or 1, done = 0, every = math.max(1, tonumber(msg.every) or 1),
    next = game.tick, ticks = {} }
  return { t = "burst_queued", id = msg.id, tick = game.tick }
end

local function burst_tick()
  local b = storage.burst
  if not b or game.tick < b.next then return end
  local m = {}
  for k, v in pairs(b.msg) do m[k] = v end
  m.path = b.msg.path:gsub("%%d", tostring(b.done))
  local r = shot(m)
  if r.t ~= "shot_error" then
    b.ticks[#b.ticks + 1] = game.tick
    b.done, b.left, b.next = b.done + 1, b.left - 1, game.tick + b.every
  else
    b.left = 0
  end
  if b.left <= 0 then
    local dir = b.msg.path:match("^(.*)/") or "capture"
    helpers.write_file(dir .. "/ticks.txt", table.concat(b.ticks, "\n") .. "\n", false)
    storage.burst = nil
  end
end

-- Removes the scene's machines, so their smoke clears (it lasts 600 ticks) and a screenshot after that is
-- the view without it: the background for measuring a plume. {"t":"stop_machines"} answers "machines_stopped".
local function stop_machines(msg)
  for _, e in pairs(storage.machines or {}) do
    if e.valid then e.destroy() end
  end
  storage.machines = nil
  storage.movers = nil
  return { t = "machines_stopped", id = msg.id }
end

-- Clears the tiles from cx-r to cx+r and cy-r to cy+r to plain grass, with no decoratives and no
-- entities but characters.
local function clear_square(surface, cx, cy, r)
  local area = { { cx - r, cy - r }, { cx + r + 1, cy + r + 1 } }
  for _, e in pairs(surface.find_entities_filtered { area = area }) do
    if e.type ~= "character" then e.destroy() end
  end
  surface.destroy_decoratives { area = area }
  local tiles = {}
  for y = cy - r, cy + r do
    for x = cx - r, cx + r do
      tiles[#tiles + 1] = { name = "grass-1", position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, false, false)
end

-- Lays a floor's tile over its rectangle (f: tile, surface index, x0..x1 and y0..y1 in map tiles).
-- The bridge hears of it, as it does of any tile change.
local function lay_floor(f)
  local surface = game.get_surface(f.surface)
  if not surface then return end
  local tiles = {}
  for y = f.y0, f.y1 do
    for x = f.x0, f.x1 do
      tiles[#tiles + 1] = { name = f.tile, position = { x, y } }
    end
  end
  surface.set_tiles(tiles, true, false, true, true)
end

-- Lays the tile of a setup's tile entry {"tile":NAME,"x0":X0,"x1":X1,"y0":Y0,"y1":Y1,"after":N} over the
-- tiles from (cx+X0, cy+Y0) to (cx+X1, cy+Y1), both ends included: at once, or N ticks later from storage.floors.
-- An unknown tile name is added to `missing`.
local function place_floor(surface, cx, cy, p, missing)
  local name = tostring(p.tile)
  if not prototypes.tile[name] then
    missing[#missing + 1] = "place tile " .. name
    return
  end
  local x0, x1 = tonumber(p.x0) or 0, tonumber(p.x1) or 0
  local y0, y1 = tonumber(p.y0) or 0, tonumber(p.y1) or 0
  local f = {
    tile = name,
    surface = surface.index,
    x0 = cx + math.min(x0, x1),
    x1 = cx + math.max(x0, x1),
    y0 = cy + math.min(y0, y1),
    y1 = cy + math.max(y0, y1),
  }
  if tonumber(p.after) then
    f.tick = game.tick + tonumber(p.after)
    storage.floors = storage.floors or {}
    table.insert(storage.floors, f)
  else
    lay_floor(f)
  end
end

-- Puts a place entry's "insert" items ([[NAME, COUNT], ...]) into the entity e, as a chest is filled. What doesn't
-- fit (or can't go in) is added to `missing` as "insert NAME".
-- The quality's name: a quality given by name, as a prototype (its name is read), or nil for normal.
local function quality_name(quality)
  if quality == nil then return "normal" end
  if type(quality) == "string" then return quality end
  local ok, name = pcall(function() return quality.name end)
  return ok and type(name) == "string" and name or "normal"
end

-- An item's name as the cases and the state name it: the name, and "name (quality)" when the quality isn't normal.
local function item_label(name, quality)
  local q = quality_name(quality)
  return q == "normal" and name or name .. " (" .. q .. ")"
end

-- A filter's item name: from a string, or a table (or object) whose name is a string or a prototype (its name is
-- taken). Nil for anything else.
local function filter_name(filter)
  if type(filter) == "string" then return filter end
  local ok, name = pcall(function()
    local n = filter.name
    if type(n) == "string" then return n end
    return n.name
  end)
  return ok and type(name) == "string" and name or nil
end

-- A filter as the cases name it (an inserter's, a splitter's or a vehicle's request): "name" for normal with "=",
-- "name (quality)" for another quality, "name (> quality)" for another comparator, and "name (any)" for a filter with
-- no quality (nil or ""). A filter with no item is "(quality)" or "(> quality)", "(normal)" for normal with "=". A bare
-- name counts as normal with "=", as the bridge reads it. Nil for a slot with no item and no quality (empty).
local function filter_label(filter)
  if type(filter) == "string" then return item_label(filter) end
  local name = filter_name(filter) or ""
  local okq, quality = pcall(function() return filter.quality end)
  local okc, comparator = pcall(function() return filter.comparator end)
  quality = okq and quality or nil
  comparator = okc and type(comparator) == "string" and comparator or "="
  if quality == nil or quality == "" then
    return name ~= "" and name .. " (any)" or nil
  end
  if name == "" then
    local inside = comparator ~= "=" and (comparator .. " " .. quality_name(quality)) or quality_name(quality)
    return "(" .. inside .. ")"
  end
  if comparator ~= "=" then return name .. " (" .. comparator .. " " .. quality_name(quality) .. ")" end
  return item_label(name, quality)
end

-- The comparator signs a label may carry (as the bridge's comparators).
local COMPARATOR_SIGNS = { [">"] = true, ["<"] = true, ["="] = true, ["≥"] = true, ["≤"] = true, ["≠"] = true }

-- A label back into its parts, for a setup's request: the item's name ("" with no item), its quality ("" for any
-- quality) and its comparator. "NAME" is normal with "=", "NAME (QUALITY)" and "NAME (> QUALITY)" as filter_label names
-- them, "NAME (any)" is any quality, and "(QUALITY)" is an item-less filter.
local function parse_label(label)
  local name, inside = string.match(label, "^(.-) ?%((.*)%)$")
  if not name then return label, "normal", "=" end
  if inside == "any" then return name, "", "=" end
  local sign, quality = string.match(inside, "^(%S+) (.+)$")
  if sign and COMPARATOR_SIGNS[sign] then return name, quality, sign end
  return name, inside, "="
end

-- 1 when the quality mod is active, else nil: the replies to setup and state carry it, so that a case that `needs`
-- the quality mod can be skipped without it (auto.py).
local function quality_flag()
  return script.active_mods["quality"] and 1 or nil
end

-- An entry's stack as a setup gives it: [NAME, COUNT] or [NAME, COUNT, QUALITY] (the quality left out when normal).
local function stack_of(it)
  local stack = { name = tostring(it[1]), count = tonumber(it[2]) or 1 }
  if it[3] ~= nil and tostring(it[3]) ~= "normal" then stack.quality = tostring(it[3]) end
  return stack
end

-- Takes every quality of the item out of an inventory (the clean-up before a case), as Factorio removes them one
-- quality at a time.
local function remove_all_qualities(inventory, name)
  for _, it in ipairs(inventory.get_contents()) do
    if it.name == name then
      inventory.remove { name = name, count = it.count, quality = it.quality and quality_name(it.quality) or nil }
    end
  end
end

-- The stack one entry of a setup's "plans" describes, written to `stack` (an empty slot). An entry is {"item": NAME} with,
-- each optional, "label", "entities" ([[NAME, DX, DY, DIR], ...], a blueprint's), "filters" ([NAME, ...], a
-- deconstruction planner's entities), "maps" ([[FROM, TO], ...], an upgrade planner's) and "pages" (a book's entries, in
-- order; `false` leaves a place empty). What can't be set is added to `missing` as "plan NAME".
local function write_plan(stack, plan, missing)
  local ok = pcall(function()
    assert(stack.set_stack { name = tostring(plan.item) })
    if plan.label then stack.label = tostring(plan.label) end
    if plan.entities then
      local list = {}
      for i, b in ipairs(plan.entities) do
        list[i] = { entity_number = i, name = b[1], position = { b[2], b[3] }, direction = b[4] }
      end
      stack.set_blueprint_entities(list)
    end
    for i, name in ipairs(plan.filters or {}) do stack.set_entity_filter(i, name) end
    for i, map in ipairs(plan.maps or {}) do
      stack.set_mapper(i, "from", { type = "entity", name = map[1] })
      stack.set_mapper(i, "to", { type = "entity", name = map[2] })
    end
  end)
  if not ok then missing[#missing + 1] = "plan " .. tostring(plan.item) end
  if not (ok and plan.pages) then return end
  local pages = stack.get_inventory(defines.inventory.item_main)
  local one = game.create_inventory(1)
  local gaps = {}
  for i, page in ipairs(plan.pages) do
    one.clear()
    if page then
      write_plan(one[1], page, missing)
    else
      -- An empty blueprint keeps the place until the later pages are in.
      one[1].set_stack { name = "blueprint" }
      gaps[#gaps + 1] = i
    end
    if pages.insert(one[1]) ~= 1 then missing[#missing + 1] = "page " .. i end
  end
  for _, i in ipairs(gaps) do pages[i].clear() end
  one.destroy()
  stack.active_index = 1
end

-- Puts a setup's "plans" into the first empty slots of the inventory, in order (see write_plan).
local function add_plans(inventory, plans, missing)
  for _, plan in ipairs(plans or {}) do
    local stack = inventory.find_empty_stack()
    if stack then write_plan(stack, plan, missing) else missing[#missing + 1] = "plan " .. tostring(plan.item) end
  end
end

-- A blueprint, planner or book as text: NAME, ":" and its label when it has one, and for a book its pages in "[", "]",
-- ", " between them, its own icons before them as " +NAME", "-" an empty place and "*" before the active page. Nil for
-- any other item.
local function plan_text(stack)
  if not (stack.is_blueprint or stack.is_blueprint_book or stack.is_deconstruction_item or stack.is_upgrade_item) then
    return nil
  end
  local text = stack.name
  if stack.label then text = text .. ":" .. stack.label end
  if not stack.is_blueprint_book then return text end
  -- A book's own icons only: a blueprint without any gives its contents' ones.
  for _, icon in ipairs(stack.preview_icons or {}) do text = text .. " +" .. icon.signal.name end
  local pages, list = stack.get_inventory(defines.inventory.item_main), {}
  for i = 1, #pages do
    local page = pages[i].valid_for_read and plan_text(pages[i]) or "-"
    list[i] = (stack.active_index == i and "*" or "") .. page
  end
  return text .. "[" .. table.concat(list, ", ") .. "]"
end

local function insert_items(e, list, missing)
  for _, it in ipairs(list or {}) do
    local stack = stack_of(it)
    local ok, got = pcall(function() return e.insert(stack) end)
    if not ok or got < stack.count then
      missing[#missing + 1] = "insert " .. item_label(stack.name, stack.quality)
    end
  end
end

-- An item filter as a place entry gives it: a name (normal, "="), or [NAME, QUALITY, COMPARATOR] (QUALITY "" is any
-- quality). The ItemFilter the game takes, or nil for an entry that is no filter (0, nil or "").
local function item_filter(f)
  if type(f) == "table" then
    local spec = { name = tostring(f[1]), comparator = tostring(f[3] or "=") }
    local quality = f[2] ~= nil and tostring(f[2]) or ""
    if quality ~= "" then spec.quality = quality end
    return spec
  end
  if type(f) == "string" and f ~= "" then
    return { name = f, quality = "normal", comparator = "=" }
  end
  return nil
end

-- A place entity's filters (an inserter's): the list, one entry for each filter slot in order: 0 (or nil) for none, a
-- name (normal, "="), or [NAME, QUALITY, COMPARATOR] (QUALITY "" is any quality). One the inserter refuses is added to
-- `missing` as "filter NAME".
local function set_filters(e, list, missing)
  for i, f in ipairs(list) do
    local spec = item_filter(f)
    if spec then
      local ok = pcall(function() e.set_filter(i, spec) end)
      if not ok then missing[#missing + 1] = "filter " .. spec.name end
    elseif f == 0 or f == nil or f == "" then
      pcall(function() e.set_filter(i, nil) end)
    end
  end
end

-- A place entity's modules: [[SLOT, NAME, QUALITY?], ...], each put into its module slot (get_module_inventory). A
-- slot the entity refuses is added to `missing` as "module NAME".
local function set_modules(e, list, missing)
  local okm, inventory = pcall(function() return e.get_module_inventory() end)
  for _, entry in ipairs(list) do
    local name = tostring(entry[2])
    local stack = { name = name, count = 1 }
    if entry[3] ~= nil and tostring(entry[3]) ~= "normal" then stack.quality = tostring(entry[3]) end
    local slot = math.floor(tonumber(entry[1]) or 0)
    local ok, set = pcall(function() return okm and inventory and inventory[slot].set_stack(stack) end)
    if not ok or set ~= true then missing[#missing + 1] = "module " .. name end
  end
end

-- A vehicle's logistic point and trash inventory, by its type: the car's and the spidertron's requester points
-- (defines.logistic_member_index) and their trash slots (defines.inventory). Another type has none.
local VEHICLE_LOGISTICS = {
  car = { member = "car_requester", trash = "car_trash" },
  ["spider-vehicle"] = { member = "spidertron_requester", trash = "spider_trash" },
}

-- A vehicle's logistic point, or nil when it has none.
local function vehicle_point(e)
  local kind = VEHICLE_LOGISTICS[e.type]
  if not kind then return nil end
  local ok, lp = pcall(function()
    return e.get_logistic_point(defines.logistic_member_index[kind.member])
  end)
  if ok then return lp end
  return nil
end

-- Deletes the force's logistic groups that a setup's `place` requests name, before any of its sections is made: a
-- named group outlives a case, so it must not keep the sections of an earlier one.
local function delete_request_groups(list)
  local names = {}
  for _, p in ipairs(list or {}) do
    for _, r in ipairs(type(p.requests) == "table" and p.requests or {}) do
      if type(r.group) == "string" then names[r.group] = true end
    end
  end
  for name in pairs(names) do
    pcall(function() game.forces.player.delete_logistic_group(name) end)
  end
end

-- Puts a `place` entry's requests into a vehicle's logistics: the force's vehicle logistics are on, the vehicle's
-- present sections are removed, then each request {group?, active?, multiplier?, slots: [[SLOT, ITEM, MIN, MAX|null]]}
-- is a section. ITEM is named as the state names it (see parse_label). A slot the game refuses is added to `missing`
-- as "request NAME".
local function set_requests(e, list, missing)
  local lp = vehicle_point(e)
  if not lp then
    missing[#missing + 1] = "logistics " .. tostring(e.name)
    return
  end
  pcall(function() e.force.vehicle_logistics = true end)
  for i = lp.sections_count, 1, -1 do
    pcall(function() lp.remove_section(i) end)
  end
  for _, r in ipairs(list) do
    local ok, section = pcall(function()
      if type(r.group) == "string" then return lp.add_section(r.group) end
      return lp.add_section()
    end)
    if not ok or not section then
      missing[#missing + 1] = "section " .. tostring(r.group or "")
    else
      if r.active ~= nil then pcall(function() section.active = r.active == true end) end
      if tonumber(r.multiplier) then pcall(function() section.multiplier = tonumber(r.multiplier) end) end
      for _, slot in ipairs(type(r.slots) == "table" and r.slots or {}) do
        local number, label = tonumber(slot[1]), tostring(slot[2])
        local name, quality, comparator = parse_label(label)
        local value = { type = "item", name = name, comparator = comparator }
        if quality ~= "" then value.quality = quality end
        local filter = { value = value, min = tonumber(slot[3]) or 0, max = tonumber(slot[4]) }
        if not pcall(function() section.set_slot(number, filter) end) then
          missing[#missing + 1] = "request " .. label
        end
      end
    end
  end
end

-- Puts a `place` entry's trash, [[NAME, COUNT], ...], into a vehicle's trash slots. One the trash refuses is added to
-- `missing` as "trash NAME".
local function vehicle_trash(e, list, missing)
  local kind = VEHICLE_LOGISTICS[e.type]
  if not kind then return end
  local ok, inv = pcall(function() return e.get_inventory(defines.inventory[kind.trash]) end)
  for _, entry in ipairs(list) do
    local name, count = tostring(entry[1]), math.floor(tonumber(entry[2]) or 0)
    local okk, got = pcall(function() return ok and inv and inv.insert { name = name, count = count } end)
    if not okk or (got or 0) < count then
      missing[#missing + 1] = "trash " .. name
    end
  end
end

-- A vehicle's logistics as the state reports them: its switch, its trash-unrequested switch and its sections, each
-- {group, active, multiplier, slots: [{slot, item, min, max}]} (max left out when there is none). Nil without a point.
local function vehicle_requests(e)
  local lp = vehicle_point(e)
  if not lp then return nil end
  local okf, on = pcall(function() return lp.enabled end)
  local okt, tu = pcall(function() return lp.trash_not_requested end)
  local out = { on = okf and on == true, trash_unrequested = okt and tu == true, requests = {} }
  for i = 1, lp.sections_count do
    local section = lp.get_section(i)
    local slots = {}
    for number, f in pairs(section.filters) do
      -- The gaps before the last used slot come as filters without a value.
      if f.value then
        slots[#slots + 1] = { slot = number, item = filter_label(f.value), min = f.min or 0, max = f.max }
      end
    end
    table.sort(slots, function(a, b) return a.slot < b.slot end)
    out.requests[#out.requests + 1] = {
      group = section.group or "", active = section.active, multiplier = section.multiplier, slots = slots,
    }
  end
  return out
end

-- Builds one entity entry of a setup's `place` list relative to the tile (cx, cy). An entry that doesn't
-- build is added to `missing`. A ghost entry builds a ghost of the entity instead.
-- Puts a `place` entry's equipment into a vehicle's grid, each piece at its cell. A piece the grid refuses is added to
-- `missing` as "equipment NAME".
local function grid_items(e, list, missing)
  local okg, grid = pcall(function() return e.grid end)
  for _, entry in ipairs(list) do
    local name = tostring(entry[1])
    local at = { x = math.floor(tonumber(entry[2]) or 0), y = math.floor(tonumber(entry[3]) or 0) }
    local ok, got = pcall(function() return okg and grid and grid.put { name = name, position = at } end)
    if not ok or not got then
      missing[#missing + 1] = "equipment " .. name
    end
  end
end

-- The map tags of a setup (see play_setup), after those of an earlier setup are gone. A tag needs a charted chunk.
local function set_map_tags(player, cx, cy, list, missing)
  for _, tag in pairs(storage.map_tags or {}) do
    if tag.valid then tag.destroy() end
  end
  storage.map_tags = {}
  for _, t in ipairs(list) do
    local x, y = cx + (tonumber(t.dx) or 0), cy + (tonumber(t.dy) or 0)
    local spec = { position = { x, y }, text = t.text and tostring(t.text) or nil }
    if type(t.icon) == "table" then
      spec.icon = { type = tostring(t.icon[1]), name = tostring(t.icon[2]) }
    end
    local ok, tag = pcall(player.force.add_chart_tag, player.surface, spec)
    if ok and tag then
      storage.map_tags[#storage.map_tags + 1] = tag
    else
      missing[#missing + 1] = "map tag " .. tostring(t.text or "")
    end
  end
end

-- The armour the character wears for a setup, in place of what it wore: `armour` is {"item": NAME, "grid": LIST}, or nil
-- for none. What can't be put on is added to `missing`.
local function wear_armour(character, armour, missing)
  local worn = character.get_inventory(defines.inventory.character_armor)
  worn.clear()
  storage.armour_on = type(armour) == "table" or nil
  if not storage.armour_on then return end
  local name = tostring(armour.item)
  local ok, got = pcall(worn.insert, { name = name })
  if not ok or got ~= 1 then
    missing[#missing + 1] = "armour " .. name
    return
  end
  grid_items(character, armour.grid or {}, missing)
  pcall(function() character.allow_dispatching_robots = true end)
  pcall(function() character.grid.inhibit_movement_bonus = false end)
end

-- The switches of the character's worn armour: {"robots": 0 or 1, "movement": 0 or 1}. Nil without an armour's grid.
local function armour_switches(character)
  local ok, grid = pcall(function() return character.grid end)
  if not (ok and grid) then return nil end
  return { robots = character.allow_dispatching_robots and 1 or 0, movement = grid.inhibit_movement_bonus and 0 or 1 }
end

-- A place entity's settings for an inserter, loader, splitter or pump, as its entry gives them (a ghost has none
-- set): the filter mode and "use_filters" (an inserter or loader), the splitter's filter and priorities, and the pump's
-- fluid filter. Each the entity refuses is added to `missing`.
local function set_place_settings(e, p, missing)
  -- A train stop's name.
  if p.stop_name ~= nil and not pcall(function() e.backer_name = tostring(p.stop_name) end) then
    missing[#missing + 1] = "stop name " .. tostring(p.stop_name)
  end
  -- An inserter's or a loader's filter mode, and an inserter's "use_filters" (filters count only while it is on).
  -- The mode is by the entity's type: a loader's type starts with "loader".
  if p.filter_mode ~= nil then
    local mode = tostring(p.filter_mode)
    local ok = false
    if e.type == "inserter" then
      ok = pcall(function() e.inserter_filter_mode = mode end)
    elseif string.find(e.type, "^loader") then
      ok = pcall(function() e.loader_filter_mode = mode end)
    end
    if not ok then missing[#missing + 1] = "filter mode " .. mode end
  end
  if p.use_filters == true and not pcall(function() e.use_filters = true end) then
    missing[#missing + 1] = "use filters " .. tostring(p.name)
  end
  -- A splitter's filter, as an item filter: a name or [NAME, QUALITY, COMPARATOR] (see item_filter).
  if p.splitter_filter ~= nil then
    local spec = item_filter(p.splitter_filter)
    if spec and not pcall(function() e.splitter_filter = spec end) then
      missing[#missing + 1] = "splitter filter " .. spec.name
    end
  end
  -- A splitter's input and output priorities, "left", "right" or "none": "priority": [input, output].
  if type(p.priority) == "table" then
    if p.priority[1] ~= nil and not pcall(function() e.splitter_input_priority = tostring(p.priority[1]) end) then
      missing[#missing + 1] = "priority " .. tostring(p.priority[1])
    end
    if p.priority[2] ~= nil and not pcall(function() e.splitter_output_priority = tostring(p.priority[2]) end) then
      missing[#missing + 1] = "priority " .. tostring(p.priority[2])
    end
  end
  -- A pump's filter: the fluid name, as its box 1 filter (amount 1, as the game takes a fluid).
  if p.fluid_filter ~= nil then
    local fluid = tostring(p.fluid_filter)
    if not pcall(function() e.set_fluid_filter(1, { name = fluid, amount = 1 }) end) then
      missing[#missing + 1] = "fluid filter " .. fluid
    end
  end
end

local function place_entity(surface, cx, cy, p, missing)
  local args = {
    name = tostring(p.name),
    position = { cx + (tonumber(p.dx) or 0) + 0.5, cy + (tonumber(p.dy) or 0) + 0.5 },
    direction = tonumber(p.dir) or 0,
    force = p.force == "enemy" and "enemy" or "player",
    raise_built = true,
    type = p.type,
    cliff_orientation = p.way,
  }
  if p.amount ~= nil then
    args.amount = tonumber(p.amount)
  end
  if p.quality ~= nil and tostring(p.quality) ~= "normal" then
    args.quality = tostring(p.quality)
  end
  if p.ghost == true then
    args.name = "entity-ghost"
    args.inner_name = tostring(p.name)
  end
  local ok, e = pcall(function()
    return surface.create_entity(args)
  end)
  if not ok or not e then
    missing[#missing + 1] = (p.ghost == true and "place ghost " or "place ") .. tostring(p.name)
  else
    if p.recipe ~= nil then
      local recipe = tostring(p.recipe)
      -- Its quality too, when the entry names one (normal when it doesn't).
      local quality = p.recipe_quality ~= nil and tostring(p.recipe_quality) or "normal"
      local ok
      if quality == "normal" then
        ok = pcall(function() e.set_recipe(recipe) end)
      else
        ok = pcall(function() e.set_recipe(recipe, quality) end)
      end
      if not ok then
        missing[#missing + 1] = "recipe " .. recipe
      end
    end
    if p.ghost ~= true then
      insert_items(e, p.insert, missing)
      set_place_settings(e, p, missing)
    end
    -- An inserter's filters, as its entry gives them (see set_filters); a ghost has none set.
    if type(p.filters) == "table" and p.ghost ~= true then
      set_filters(e, p.filters, missing)
    end
    -- Modules, as "modules": [[SLOT, NAME, QUALITY?], ...] (a ghost has no module inventory to fill).
    if type(p.modules) == "table" and p.ghost ~= true then
      set_modules(e, p.modules, missing)
    end
    -- A vehicle's equipment, each piece at its cell: "grid": [[NAME, X, Y], ...] (a ghost has no grid).
    if type(p.grid) == "table" and p.ghost ~= true then
      grid_items(e, p.grid, missing)
    end
    -- A vehicle's logistics: its requests (sections) and its trash, as the entry says (a ghost has neither).
    if type(p.requests) == "table" and p.ghost ~= true then
      set_requests(e, p.requests, missing)
    end
    if type(p.trash) == "table" and p.ghost ~= true then
      vehicle_trash(e, p.trash, missing)
    end
    -- Its health, a fraction of its full health, once it's built (a ghost has none).
    if tonumber(p.health) and p.ghost ~= true then
      local ok = pcall(function() e.health = tonumber(p.health) * e.max_health end)
      if not ok then missing[#missing + 1] = "health " .. tostring(p.name) end
    end
    -- Marked for deconstruction, as the player's own order (the red cross); a ghost is not ordered.
    if p.marked == true and p.ghost ~= true then
      local ok, ordered = pcall(function() return e.order_deconstruction("player") end)
      if not ok or ordered ~= true then
        missing[#missing + 1] = "mark " .. tostring(p.name)
      end
    end
    if tonumber(p.blast_after) then
      storage.blasts = storage.blasts or {}
      table.insert(storage.blasts, { tick = game.tick + tonumber(p.blast_after), surface = surface.index, position = e.position })
    end
  end
  return ok and e or nil
end

-- Lays one item on the ground at the entry's spot (one with "stack", the item's name; see play_setup).
local function place_item_on_ground(surface, cx, cy, p, missing)
  local position = { cx + (tonumber(p.dx) or 0) + 0.5, cy + (tonumber(p.dy) or 0) + 0.5 }
  local ok, e = pcall(function()
    return surface.create_entity { name = "item-on-ground", position = position, stack = { name = tostring(p.stack), count = 1 } }
  end)
  if not ok or not e then
    missing[#missing + 1] = "place item " .. tostring(p.stack)
  end
end

-- Builds each entry of a setup's `place` list: an entity, a tile entry (one with "tile", see place_floor), or an
-- item on the ground (one with "stack", see place_item_on_ground).
local function place_entities(surface, cx, cy, list, missing)
  local fluids = {}
  delete_request_groups(list)
  for _, p in ipairs(list or {}) do
    if p.tile ~= nil then
      place_floor(surface, cx, cy, p, missing)
    elseif p.stack ~= nil then
      place_item_on_ground(surface, cx, cy, p, missing)
    else
      local e = place_entity(surface, cx, cy, p, missing)
      if e and type(p.fluid) == "table" then
        fluids[#fluids + 1] = { e = e, name = tostring(p.fluid[1]), amount = tonumber(p.fluid[2]) or 0 }
      end
    end
  end
  -- A fluid is set once every entity is in place: a pipeline's share is the box it is set in.
  for _, f in ipairs(fluids) do
    local ok = pcall(function() f.e.set_fluid(1, { name = f.name, amount = f.amount }) end)
    if not ok then missing[#missing + 1] = "fluid " .. f.name end
  end
end

-- Sets the character's guns (a setup's "guns": [[GUN, AMMO, COUNT], ...]): its gun and ammo slots are emptied, then
-- each entry fills the next slot with one GUN and COUNT of AMMO (set_stack), and slot 1 is selected. An entry that
-- can't be set is added to `missing` as "gun NAME" or "ammo NAME". No character: "guns" is missing.
local function set_guns(player, list, missing)
  local character = player.character
  local guns = character and character.get_inventory(defines.inventory.character_guns)
  local ammo = character and character.get_inventory(defines.inventory.character_ammo)
  if not guns or not ammo then
    missing[#missing + 1] = "guns"
    return
  end
  guns.clear()
  ammo.clear()
  for i, entry in ipairs(list) do
    local gun, bullets = tostring(entry[1]), tostring(entry[2])
    local count = math.floor(tonumber(entry[3]) or 1)
    -- set_stack raises or returns false when the slot refuses the stack: either way it is missing.
    local ok, set = pcall(function() return guns[i].set_stack { name = gun, count = 1 } end)
    if not ok or set == false then
      missing[#missing + 1] = "gun " .. gun
    end
    ok, set = pcall(function() return ammo[i].set_stack { name = bullets, count = count } end)
    if not ok or set == false then
      missing[#missing + 1] = "ammo " .. bullets
    end
  end
  character.selected_gun_index = 1
end

-- A setup's "character_health" (see play_setup): the character's health is kept at most the setup's number while
-- the character stands within half a tile of the spot it had then. Called from play_setup and on every tick.
local function keep_health()
  local keep = storage.health_keep
  local character = keep.character
  if not character.valid then
    storage.health_keep = nil
    return
  end
  local dx, dy = character.position.x - keep.at.x, character.position.y - keep.at.y
  if dx * dx + dy * dy > 0.25 then
    storage.health_keep = nil
    return
  end
  if character.health > keep.health then
    character.health = keep.health
  end
end

-- Cancels everything in the character's crafting queue, from its last entry, as a player's cancel does: the
-- ingredients go back to the character (and the prerequisites with them). Errors are left out (pcall).
local function cancel_crafting(character)
  local ok, queue = pcall(function() return character.crafting_queue end)
  if not ok or not queue then return end
  for i = #queue, 1, -1 do
    pcall(character.cancel_crafting, { index = i, count = queue[i].count })
  end
end

-- The character's crafting queue as [[NAME, COUNT, PREREQUISITE], ...] in the queue's order (the entry being made
-- first). Empty when there is none.
local function queue_state(character)
  local out = {}
  local ok, queue = pcall(function() return character and character.crafting_queue end)
  if ok and queue then
    for _, entry in ipairs(queue) do
      local recipe = type(entry.recipe) == "table" and entry.recipe.name or entry.recipe
      out[#out + 1] = { tostring(recipe), entry.count, entry.prerequisite and true or false }
    end
  end
  return out
end

-- {"t":"setup","research":true,"items":[[name, count], ...],"quickbar":[name or "", ...],
--  "clear":R,"place":[{"name":N,"dx":DX,"dy":DY,"dir":D,"type":T,"ghost":G}, ...],"x":X,"y":Y}: gets player 1
-- ready for a play case: every technology researched, the items in its character's main inventory, and
-- the quickbar's first slots (page 1 first) set to the names given ("" leaves a slot alone). A setup with a
-- "quickbar" key, even [], first clears all 100 quickbar slots and puts rows 1 and 2 on pages 1 and 2.
-- "clear" (a number R) clears the square of R tiles either side of the tile (X,Y) to grass, and "place"
-- builds each entity at (X+DX, Y+DY), facing D (defines.direction: 0 north, 4 east, 8 south, 12 west,
-- default 0); "insert" ([[NAME, COUNT], ...]) puts those items into the entity once it is built (a chest's
-- contents); T, "input" or "output", is for undergrounds only; G true builds a ghost of N instead; M true
-- orders the entity's deconstruction (its red cross, as the player's own mark), not for a ghost.
-- A, a number, sets the amount of a resource such as iron-ore ("amount":A in an entry), and "way" the piece of a
-- cliff ("west-to-east"), whose spot must be on the cliffs' grid of 4 tiles. "blast_after":N throws a cliff explosive at
-- the entry's spot N ticks later.
-- A `place` entry with "tile" (a tile name, such as water or landfill) and "x0", "x1", "y0", "y1" (tiles from
-- the same (X,Y), both ends included) lays that tile over the rectangle, as the game does when a floor is laid;
-- "after":N lays it N ticks later instead.
-- A `place` entry with "stack" (an item's name) and "dx", "dy" lays one of that item on the ground at (X+DX, Y+DY),
-- as a dropped item lies; it has no "name".
-- A `place` entity may have "insert": [[NAME, COUNT], ...], put into it after it is built (a chest's contents); an entry
-- may have a third field, its quality ([NAME, COUNT, QUALITY]).
-- A `place` inserter may have "filters": a list with one entry for each filter slot in order: 0 for none, a NAME (normal,
-- "="), or [NAME, QUALITY, COMPARATOR] ("" as the quality is any quality). Set after it is built (see set_filters).
-- A `place` entity may have "quality": NAME, built in that quality (a ghost of it too); "normal" or none is the
-- game's default.
-- A `place` entity may have "health": F, a fraction (0 to 1) of its full health it's set to after it's built
-- (a ghost has none).
-- A `place` entity may have "recipe": NAME, set on it with set_recipe after it is built (a crafting machine's
-- recipe). One that can't be set is added to `missing` as "recipe NAME". "recipe_quality": NAME sets the recipe in
-- that quality (normal when it is left out).
-- A `place` inserter or loader may have "filter_mode": "whitelist" or "blacklist" (a loader also "none"), set as its
-- inserter_filter_mode or loader_filter_mode by the entity's type; and an inserter "use_filters": true, which turns
-- its filters on. A mode the entity refuses is added to `missing` as "filter mode NAME".
-- A `place` splitter may have "priority": [INPUT, OUTPUT], each "left", "right" or "none", set as its
-- splitter_input_priority and splitter_output_priority; and "splitter_filter": NAME or [NAME, QUALITY, COMPARATOR] (as
-- an inserter's filter entry). One refused is added to `missing` ("priority NAME", "splitter filter NAME").
-- A `place` pump may have "fluid_filter": NAME, its filter (set_fluid_filter on box 1, amount 1); one refused is added
-- to `missing` as "fluid filter NAME".
-- A `place` entity may have "modules": [[SLOT, NAME, QUALITY?], ...], each module put in its slot of the module inventory
-- (get_module_inventory, a set_stack); a ghost has none. One refused is added to `missing` as "module NAME".
-- Each item named in `items` is first taken out of the main inventory altogether (every quality of it), so the count
-- it ends with is the setup's own, not what an earlier case left there. An `items` or `insert` entry may have a third
-- field, its quality ([NAME, COUNT, QUALITY]); normal when it is left out. A setup with `items` also empties the character's trash and
-- clears the filters of its main inventory's slots. It also cancels the character's crafting queue (cancel_crafting).
-- Every setup sets the character's crafting speed modifier to its "craft_speed" (a number; 0 when none), so -0.99
-- keeps the crafts from finishing while the case runs.
-- It also calms the enemies within 200 tiles of the spot (calm_enemies), so no attack disturbs the case.
-- A `place` entity may have "force": "enemy", built for the enemy force instead of the player's.
-- A `place` entity may have "fluid": [NAME, AMOUNT]: after every entry is placed, its box 1 (its share of its pipeline)
-- is set to that fluid with set_fluid (one that can't be set is added to `missing` as "fluid NAME").
-- "guns": [[GUN, AMMO, COUNT], ...] sets the character's guns (see set_guns). "fight": true turns the cease-fires
-- between the player and the enemy off after calm_enemies, and sets the player's bullet and grenade
-- modifiers to 0 (fight_enemies).
-- Every setup first gives the character its full health back (max_health).
-- "character_health": N keeps the character's health at most N (its full health is 250) while it stands within
-- half a tile of where the setup ran (keep_health). It ends when the character moves, dies or another setup runs.
-- A setup without a character (an earlier case died) is refused: its respawn is asked for (ticks_to_respawn 1),
-- and the reply says to run the case again.
-- "plans": [PLAN, ...] puts blueprints, planners and books into the main inventory after the items (see write_plan).
-- "armour": {"item": NAME, "grid": [[NAME, X, Y], ...]} puts an armour on the character, with its equipment; the next
-- setup without one takes it off again. Both switches (personal roboports, exoskeletons) start on.
-- "map_tags": [{"dx", "dy", "text", "icon": [TYPE, NAME]}, ...] puts tags on the map at X + dx, Y + dy (text and icon
-- each optional, not both left out). Every setup first takes the tags an earlier one put there off again.
-- look.py adds X and Y from the case's `at`.
local function play_setup(msg)
  storage.blasts = nil -- an earlier case's explosives that are still to come
  storage.floors = nil -- and the floors still to come
  storage.health_keep = nil -- and the character's health kept
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  if not player.character then
    player.ticks_to_respawn = 1
    local why = "no character (an earlier case died): asked for its respawn, run the case again"
    return { t = "shot_error", id = msg.id, error = why }
  end
  -- Every setup starts the character at full health (a case that hurt it leaves it hurt); character_health below
  -- may lower it again.
  player.character.health = player.character.max_health
  if msg.research then
    game.forces.player.research_all_technologies()
    storage.all_researched = true
  end
  local inventory = player.character and player.character.get_main_inventory() or player.get_main_inventory()
  local missing = {}
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  if type(msg.clear) == "number" then
    clear_square(player.surface, cx, cy, math.floor(msg.clear))
  end
  calm_enemies(player.surface, cx, cy)
  if msg.fight then fight_enemies() end
  place_entities(player.surface, cx, cy, msg.place, missing)
  set_map_tags(player, cx, cy, msg.map_tags or {}, missing)
  -- Every setup crafts at the game's speed unless it says otherwise (craft_speed; a case sets -0.99 to keep crafts
  -- from finishing while it runs). A setup with items first cancels the character's crafting queue, so that the
  -- ingredients come back before the items are counted.
  pcall(function() player.character.character_crafting_speed_modifier = tonumber(msg.craft_speed) or 0 end)
  if msg.items ~= nil then cancel_crafting(player.character) end
  for _, it in ipairs(msg.items or {}) do
    remove_all_qualities(inventory, tostring(it[1]))
  end
  if msg.only_items then
    -- Nothing but the setup's items: what earlier cases left would shift the sorted slot numbers.
    for i = 1, #inventory do
      pcall(inventory.set_filter, i, nil)
    end
    inventory.clear()
  end
  for _, it in ipairs(msg.items or {}) do
    local stack = stack_of(it)
    local ok, got = pcall(function() return inventory.insert(stack) end)
    if not ok or got < stack.count then
      missing[#missing + 1] = item_label(stack.name, stack.quality)
    end
  end
  add_plans(inventory, msg.plans, missing)
  if msg.items ~= nil then
    -- A setup with items starts the character's trash empty and with no slot filters, as the window's cases need.
    local trash = player.character and player.character.get_inventory(defines.inventory.character_trash)
    if trash then trash.clear() end
    for i = 1, #inventory do
      pcall(inventory.set_filter, i, nil)
    end
  end
  if msg.quickbar ~= nil then
    -- A setup with a quickbar starts from an empty one: all 100 slots cleared, rows 1 and 2 on pages 1 and 2.
    for i = 1, 100 do
      pcall(player.set_quick_bar_slot, math.ceil(i / 10), (i - 1) % 10 + 1, nil)
    end
    pcall(player.set_active_quick_bar_page, 1, 1)
    pcall(player.set_active_quick_bar_page, 2, 2)
  end
  for i, name in ipairs(msg.quickbar or {}) do
    if name ~= "" then
      local page, slot = math.ceil(i / 10), (i - 1) % 10 + 1
      if not pcall(player.set_quick_bar_slot, page, slot, name) then
        missing[#missing + 1] = "quickbar " .. name
      end
    end
  end
  if type(msg.armour) == "table" or storage.armour_on then
    wear_armour(player.character, msg.armour, missing)
  end
  if type(msg.guns) == "table" then
    set_guns(player, msg.guns, missing)
  end
  if msg.character_health ~= nil then
    local health = tonumber(msg.character_health)
    if health and player.character then
      storage.health_keep = { character = player.character, at = player.character.position, health = health }
      keep_health()
    else
      missing[#missing + 1] = "character_health"
    end
  end
  return { t = "setup_done", id = msg.id, missing = missing, quality = quality_flag() }
end

-- Rounds a number to the nearest 1/256, so that offsets compare cleanly in JSON.
local function round256(v)
  return math.floor(v * 256 + 0.5) / 256
end

-- The items in all of an entity's inventories, as {LABEL = COUNT}: the name, and "name (quality)" for an item of
-- another quality. An inventory that is nil is skipped. An entity whose inventories can't be read counts as empty.
local function contents_of(e)
  local contents = {}
  local ok = pcall(function()
    for i = 1, e.get_max_inventory_index() do
      local inv = e.get_inventory(i)
      if inv then
        for _, it in ipairs(inv.get_contents()) do
          local label = item_label(it.name, it.quality)
          contents[label] = (contents[label] or 0) + it.count
        end
      end
    end
  end)
  if not ok then
    return {}
  end
  return contents
end

-- {"t":"state","x":X,"y":Y,"r":R}: lists the player force's entities and ghosts within R tiles (default 10) of
-- the tile (X,Y), counts the player's main inventory and names the item on the cursor. Each entity is
-- {"name","type","ghost","dx","dy","dir"}, with dx and dy from the tile's centre. A floor's ghost is one too, named by its tile. Undergrounds also get "io"
-- ("input" or "output"), and "mirror":true is given only for a mirrored entity. "marked":true is given only for
-- an entity marked for deconstruction (to_be_deconstructed). "q":NAME is its quality, given only when it isn't normal
-- (a ghost's too). "up":"NAME" or "NAME (QUALITY)" is the target of an upgrade mark (to_be_upgraded), given only
-- when there is one. "health":H, its health as a fraction of its full
-- health to 2 places, is given only for a damaged real entity (not a ghost). A real entity with items in its
-- inventories has "contents", {NAME: COUNT} over all of them (left out when it has none). An entity with a recipe
-- (a crafting machine) has "recipe", the recipe's name; left out when it has none (get_recipe raises for an
-- entity without one). With "floors", a list of [dx, dy], the reply has "floors": the name of the tile at
-- (X + dx, Y + dy) for each, in the same order (left out when the message has no list). The reply is
-- {"t":"state","entities","inventory","cursor"}, plus "floors" when asked: an empty cursor is "", and an empty
-- list or inventory arrives as [].
-- The entities are the player's and the enemy's. An entity of the enemy has "force":"enemy"; the player's have no
-- "force" field. "gun" is the name of the character's selected gun, left out when there is none.
-- "stands" is {"dx","dy"}, the character's position in tiles from the tile's corner, left out without one.
-- "character" is the character's unit number, 0 when there is none (a respawn gives a new one).
-- "quickbar" is {"N": NAME} for each filled quickbar slot N (1 to 100: page 1's slots, then page 2's, ...), and
-- "quickbar_pages" is the pages of rows 1 and 2 (a list). Both are read from the game, as the player has them.
-- "trash" is {NAME: COUNT} for the character's trash slots; "slots" is {"N": [NAME, COUNT]} for each filled slot N of
-- the main inventory; "filters" is {"N": NAME} for each main slot with a filter. All are read from the game.
-- Every item named here (the inventory, the trash, the slots, the quickbar, the cursor, the entities' contents, the chest
-- and machine slots) is named by item_label: "NAME (QUALITY)" when the quality isn't normal. The filters are named by
-- filter_label ("NAME (QUALITY)", "NAME (> QUALITY)" for another comparator, "NAME (any)" for any quality).
-- "quality": 1 is given when the quality mod is active (quality_flag; setup_done has it too).
-- "queue" is the character's crafting queue as [[NAME, COUNT, PREREQUISITE], ...] (see queue_state).
-- With "chest", a [dx, dy], the reply has "chest_slots" ({"N": [NAME, COUNT]} for the filled slots of the chest at
-- (X + dx, Y + dy), as "slots" does) and "chest_bar" (the chest's limit as its usable slots: get_bar() - 1). Both are
-- left out when the request has no "chest", and nil when there is no chest there.
local function quickbar_state(player)
  local items = {}
  for i = 1, 100 do
    local ok, slot = pcall(player.get_quick_bar_slot, math.ceil(i / 10), (i - 1) % 10 + 1)
    -- An empty slot answers nil; one with something that isn't an item filter has no name.
    local okn, name = pcall(function() return slot and slot.filter and slot.filter.name end)
    local okq, quality = pcall(function() return slot.filter.quality end)
    if ok and okn and name then items[tostring(i)] = item_label(name, okq and quality or nil) end
  end
  local pages = {}
  for row = 1, 2 do
    local ok, page = pcall(player.get_active_quick_bar_page, row)
    pages[row] = ok and page or row
  end
  return items, pages
end

-- The character's trash contents as {LABEL: COUNT}, its main inventory's filled slots as {"N": [LABEL, COUNT]}, and the
-- main inventory's slot filters as {"N": LABEL} (filtered slots only; see item_label), and its blueprints, planners and
-- books as {"N": TEXT} (see plan_text). Read by pcall where the game may refuse.
local function inventory_state(player)
  local character = player.character
  local trash, slots, filters, plans = {}, {}, {}, {}
  local main = character and character.get_main_inventory()
  if main then
    for i = 1, #main do
      local stack = main[i]
      if stack.valid_for_read then
        slots[tostring(i)] = { item_label(stack.name, stack.quality), stack.count }
        plans[tostring(i)] = plan_text(stack)
      end
      local okf, filter = pcall(main.get_filter, i)
      if okf and filter then
        local name = filter_name(filter)
        local okq, quality = pcall(function() return filter.quality end)
        if name then filters[tostring(i)] = item_label(name, okq and quality or nil) end
      end
    end
  end
  local okt, tr = pcall(function() return character and character.get_inventory(defines.inventory.character_trash) end)
  if okt and tr then
    for _, it in ipairs(tr.get_contents()) do
      local label = item_label(it.name, it.quality)
      trash[label] = (trash[label] or 0) + it.count
    end
  end
  return trash, slots, filters, plans
end

-- The chest at the tile (x, y) as its filled slots {"N": [NAME, COUNT]} and its limit: get_bar() - 1, the slots that
-- take items (the whole chest's count when there is no limit). Both nil when no container is there. Read by pcall,
-- as the other inventories are.
local function chest_state(surface, x, y)
  local found = surface.find_entities_filtered {
    area = { { x, y }, { x + 1, y + 1 } },
    type = { "container", "logistic-container" },
  }
  local e = found[1]
  if not e then return nil, nil end
  local slots = {}
  local okc, inv = pcall(function() return e.get_inventory(defines.inventory.chest) end)
  if not okc or not inv then return {}, nil end
  for i = 1, #inv do
    local stack = inv[i]
    if stack.valid_for_read then slots[tostring(i)] = { item_label(stack.name, stack.quality), stack.count } end
  end
  local okb, bar = pcall(function() return inv.get_bar() end)
  return slots, (okb and bar) and bar - 1 or nil
end

-- An inserter's settings: its filters ({"N": NAME}, the set ones), whether it uses them, their mode and its hand size.
-- Each read by pcall, as a version may not have it.
local function inserter_settings(e)
  local filters = {}
  local okc, count = pcall(function() return e.filter_slot_count end)
  for i = 1, (okc and count or 0) do
    local okf, filter = pcall(function() return e.get_filter(i) end)
    local label = okf and filter and filter_label(filter)
    if label then filters[tostring(i)] = label end
  end
  local oku, use = pcall(function() return e.use_filters end)
  local okm, mode = pcall(function() return e.inserter_filter_mode end)
  local oks, size = pcall(function() return e.inserter_stack_size_override end)
  return {
    filters = filters, use = oku and use == true, mode = okm and mode or "",
    size = oks and tonumber(size) or 0,
  }
end

-- A splitter's settings: its input and output priorities ("none", "left" or "right") and its filter's name ("" for
-- none). Each read by pcall.
local function splitter_settings(e)
  local oki, input = pcall(function() return e.splitter_input_priority end)
  local oko, output = pcall(function() return e.splitter_output_priority end)
  local okf, filter = pcall(function() return e.splitter_filter end)
  return {
    input = oki and input or "", output = oko and output or "", filter = okf and filter and filter_label(filter) or "",
  }
end

-- A turret's targets: the names of its priority targets, in order, and whether it ignores the unlisted ones. Each read
-- by pcall, as a version may not have them.
local function turret_settings(e)
  local list = {}
  local okp, targets = pcall(function() return e.priority_targets end)
  for _, proto in ipairs(okp and targets or {}) do
    list[#list + 1] = type(proto) == "string" and proto or proto.name
  end
  local oki, ignore = pcall(function() return e.ignore_unprioritised_targets end)
  return { targets = list, ignore = oki and ignore == true }
end

-- A pump's filter: the name of its fluid filter ("" for none). Read by pcall.
local function pump_settings(e)
  local okf, filter = pcall(function() return e.get_fluid_filter(1) end)
  return { filter = okf and filter_name(filter) or "" }
end

-- A storage tank's or pipe's fluid: the entity's own (its box 1), else its pipeline's, and their amounts in whole units
-- (rounded): `amount` the entity's own and `pipeline` its pipeline's. Read by pcall.
local function tank_settings(e)
  local okf, own = pcall(function() return e.get_fluid(1) end)
  local okp, pipe = pcall(function() return e.has_fluid_segment(1) and e.get_fluid_segment_fluid(1) or nil end)
  own = okf and own or nil
  pipe = okp and pipe or nil
  local src = own or pipe
  return {
    fluid = src and src.name or "",
    amount = math.floor(((own and own.amount) or 0) + 0.5),
    pipeline = math.floor(((pipe and pipe.amount) or 0) + 0.5),
  }
end

-- The turret types: the ammo, electric and fluid turrets. An electric or fluid turret has no inventories of its own.
local TURRET_TYPES = { ["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true }

-- The machine at [dx, dy] of the request, as its places: {role: {"N": [NAME, COUNT]}} for input, output, fuel, burnt
-- and modules (a place with nothing is left out), and its recipe's name ("" for none). Each inventory is read by pcall,
-- as a type may not have it. An inserter's, a splitter's, a turret's or a pump's settings are its third value (see the
-- readers above), else nil. Nil when there is no entity there.
-- A vehicle's equipment as a list of [NAME, X, Y] (each piece's top left cell), by row and then by column. A grid
-- with no pieces is an empty list.
local function vehicle_grid(e)
  local list = {}
  local ok, pieces = pcall(function() return e.grid.equipment end)
  for _, piece in ipairs(ok and pieces or {}) do
    list[#list + 1] = { piece.name, math.floor(piece.position.x), math.floor(piece.position.y) }
  end
  table.sort(list, function(a, b)
    if a[3] ~= b[3] then return a[3] < b[3] end
    return a[2] < b[2]
  end)
  return list
end

local function machine_state(surface, x, y)
  local found = surface.find_entities_filtered {
    area = { { x, y }, { x + 1, y + 1 } },
    type = {
      "assembling-machine", "furnace", "lab", "mining-drill", "boiler", "reactor", "ammo-turret", "electric-turret",
      "fluid-turret", "car", "spider-vehicle", "inserter", "splitter", "lane-splitter", "pump", "storage-tank", "pipe", "pipe-to-ground",
    },
  }
  local e = found[1]
  if not e then return nil, nil end
  -- The slots of the first of these inventories that this version of the game and this entity have.
  local function places(names)
    local out = {}
    for _, name in ipairs(names or {}) do
      local ok, inv = pcall(function() return e.get_inventory(defines.inventory[name]) end)
      if ok and inv then
        for i = 1, #inv do
          local stack = inv[i]
          if stack.valid_for_read then out[tostring(i)] = { item_label(stack.name, stack.quality), stack.count } end
        end
        return out
      end
    end
    return out
  end
  local names = ({
    ["assembling-machine"] = {
      input = { "crafter_input", "assembling_machine_input" },
      output = { "crafter_output", "assembling_machine_output" },
      modules = { "crafter_modules", "assembling_machine_modules" },
    },
    furnace = {
      input = { "crafter_input", "furnace_source" },
      output = { "crafter_output", "furnace_result" },
      modules = { "crafter_modules", "furnace_modules" },
    },
    lab = { input = { "lab_input" }, modules = { "lab_modules" } },
    ["mining-drill"] = { modules = { "mining_drill_modules" } },
    boiler = {},
    reactor = {},
    ["ammo-turret"] = { turret_ammo = { "turret_ammo" } },
    ["electric-turret"] = {},
    ["fluid-turret"] = {},
    car = { car_ammo = { "car_ammo" }, trunk = { "car_trunk" }, vtrash = { "car_trash" } },
    ["spider-vehicle"] = { car_ammo = { "spider_ammo" }, trunk = { "spider_trunk" }, vtrash = { "spider_trash" } },
    inserter = {},
    splitter = {},
    ["lane-splitter"] = {},
    pump = {},
    ["storage-tank"] = {},
    pipe = {},
    ["pipe-to-ground"] = {},
  })[e.type]
  -- An ammo turret's ammo is the inventory number of its fuel, so it has no fuel or burnt slots of its own.
  local turret = e.type == "ammo-turret"
  local slots = {
    input = places(names.input),
    output = places(names.output),
    fuel = turret and {} or places({ "fuel" }),
    burnt = turret and {} or places({ "burnt_result" }),
    modules = places(names.modules),
    turret_ammo = places(names.turret_ammo),
    car_ammo = places(names.car_ammo),
    trunk = places(names.trunk),
    vtrash = places(names.vtrash),
  }
  local okr, recipe = pcall(function() return e.get_recipe() end)
  local settings
  if e.type == "inserter" then
    settings = inserter_settings(e)
  elseif e.type == "splitter" or e.type == "lane-splitter" then
    settings = splitter_settings(e)
  elseif TURRET_TYPES[e.type] then
    settings = turret_settings(e)
  elseif e.type == "pump" then
    settings = pump_settings(e)
  elseif e.type == "storage-tank" or e.type == "pipe" or e.type == "pipe-to-ground" then
    settings = tank_settings(e)
  end
  -- A vehicle's grid (its pieces, see vehicle_grid) and whether its logistics run while it moves (in the settings).
  -- A thing with no grid gives nil for both.
  local okg, has_grid = pcall(function() return e.grid ~= nil end)
  local grid
  if okg and has_grid then
    grid = vehicle_grid(e)
    settings = settings or {}
    local okl, on = pcall(function() return e.enable_logistics_while_moving end)
    settings.logistics = okl and on == true
  end
  return slots, (okr and recipe) and recipe.name or "", settings, grid, vehicle_requests(e)
end

local function state(msg)
  local player = game.get_player(1)
  if not player then
    return { t = "shot_error", id = msg.id, error = "no player" }
  end
  local cx, cy = math.floor(tonumber(msg.x) or 0), math.floor(tonumber(msg.y) or 0)
  local r = math.floor(tonumber(msg.r) or 10)
  local found = player.surface.find_entities_filtered {
    area = { { cx - r, cy - r }, { cx + r + 1, cy + r + 1 } },
    force = { "player", "enemy" },
  }
  local entities = {}
  for _, e in pairs(found) do
    if e.type ~= "character" then
      local ghost = e.type == "entity-ghost" or e.type == "tile-ghost"
      local item = {
        name = ghost and e.ghost_name or e.name,
        type = ghost and e.ghost_type or e.type,
        ghost = ghost,
        dx = round256(e.position.x - (cx + 0.5)),
        dy = round256(e.position.y - (cy + 0.5)),
        dir = e.direction,
      }
      if e.force.name ~= "player" then item.force = e.force.name end
      if item.type == "underground-belt" then
        local ok, io_type = pcall(function() return e.belt_to_ground_type end)
        if ok and io_type then item.io = io_type end
      end
      local okm, mirrored = pcall(function() return e.mirroring end)
      if okm and mirrored == true then item.mirror = true end
      -- Marked for deconstruction (the red cross). Read by pcall, as the other flags are: a ghost may not answer.
      local okd, marked = pcall(function() return e.to_be_deconstructed() end)
      if okd and marked == true then item.marked = true end
      -- Its quality, when it isn't normal (a ghost's too). Marked for upgrade: the target's name, with its quality
      -- when that isn't normal ("NAME" or "NAME (QUALITY)"), as item_label names an item.
      local okq, quality = pcall(function() return quality_name(e.quality) end)
      if okq and quality ~= "normal" then item.q = quality end
      local oku, upgrading = pcall(function() return e.to_be_upgraded() end)
      if oku and upgrading == true then
        local okt, target, target_quality = pcall(function() return e.get_upgrade_target() end)
        if okt and target then item.up = item_label(target.name, target_quality) end
      end
      if not ghost then
        local contents = contents_of(e)
        if next(contents) ~= nil then item.contents = contents end
      end
      local okr, recipe = pcall(function() return e.get_recipe() end)
      if okr and recipe then item.recipe = recipe.name end
      if not ghost then
        local okh, ratio = pcall(function() return e.health / e.max_health end)
        if okh and ratio and ratio < 1 then item.health = math.floor(ratio * 100 + 0.5) / 100 end
      end
      entities[#entities + 1] = item
    end
  end
  table.sort(entities, function(a, b)
    if a.dy ~= b.dy then return a.dy < b.dy end
    if a.dx ~= b.dx then return a.dx < b.dx end
    if a.name ~= b.name then return a.name < b.name end
    return (not a.ghost) and b.ghost
  end)
  local inventory = {}
  local main = player.character and player.character.get_main_inventory() or player.get_main_inventory()
  if main then
    for _, it in ipairs(main.get_contents()) do
      local label = item_label(it.name, it.quality)
      inventory[label] = (inventory[label] or 0) + it.count
    end
  end
  local cs = player.cursor_stack
  local cursor = (cs and cs.valid_for_read) and item_label(cs.name, cs.quality) or ""
  local floors
  if type(msg.floors) == "table" then
    floors = {}
    for i, d in ipairs(msg.floors) do
      local tile = player.surface.get_tile(cx + math.floor(tonumber(d[1]) or 0), cy + math.floor(tonumber(d[2]) or 0))
      floors[i] = tile.name
    end
  end
  local gun
  local character = player.character
  local guns = character and character.get_inventory(defines.inventory.character_guns)
  local index = character and character.selected_gun_index
  local slot = guns and index and guns[index]
  if slot and slot.valid_for_read then gun = slot.name end
  local unit = character and character.unit_number or 0
  local quickbar, quickbar_pages = quickbar_state(player)
  local trash, slots, filters, plans = inventory_state(player)
  -- The chest at [dx, dy] of the request, when it is asked for: its slots and its limit.
  local chest_slots, chest_bar
  if type(msg.chest) == "table" then
    chest_slots, chest_bar = chest_state(player.surface, cx + math.floor(tonumber(msg.chest[1]) or 0),
      cy + math.floor(tonumber(msg.chest[2]) or 0))
  end
  -- The machine at [dx, dy] of the request, when it is asked for: its places and its recipe.
  local machine_slots, machine_recipe, machine_settings, machine_grid, machine_requests
  if type(msg.machine) == "table" then
    machine_slots, machine_recipe, machine_settings, machine_grid, machine_requests = machine_state(player.surface,
      cx + math.floor(tonumber(msg.machine[1]) or 0), cy + math.floor(tonumber(msg.machine[2]) or 0))
  end
  return {
    t = "state", id = msg.id, entities = entities, inventory = inventory, cursor = cursor, floors = floors, gun = gun,
    quality = quality_flag(),
    machine_slots = machine_slots, machine_recipe = machine_recipe, machine_settings = machine_settings,
    machine_grid = machine_grid, machine_requests = machine_requests,
    character = unit, quickbar = quickbar, quickbar_pages = quickbar_pages, trash = trash, slots = slots,
    filters = filters, plans = plans, queue = queue_state(character), chest_slots = chest_slots, chest_bar = chest_bar,
    switches = character and armour_switches(character) or nil,
    -- Where the character stands, in tiles from the tile's corner (its spot after `goto` is 0, 0). Nil without one.
    stands = character and { dx = round256(character.position.x - cx), dy = round256(character.position.y - cy) } or nil,
  }
end

-- {"t":"save","id":N,"name":NAME} saves the game as saves/_autosave-NAME.zip in the write dir, so a run
-- can start from it. The name is letters, digits, dashes and underscores only. The reply is
-- {"t":"saved","id":N,"name":NAME}.
local function save_game(msg)
  local name = tostring(msg.name or "")
  if not name:find("^[%w%-_]+$") then
    return { t = "shot_error", id = msg.id, error = "bad name" }
  end
  game.auto_save(name)
  return { t = "saved", id = msg.id, name = name }
end

-- {"t":"census","id":N,"x":X,"y":Y,"r":R} counts the inserters in the square of half-size R (clamped to
-- 1 to 200) around X,Y: total, and busy (working, or holding a stack). The reply is
-- {"t":"census","id":N,"total":T,"busy":B}.
local function census(msg)
  local surface = game.surfaces[msg.surface or "nauvis"]
  if not surface then
    return { t = "shot_error", id = msg.id, error = "no surface" }
  end
  local x, y = tonumber(msg.x) or 0, tonumber(msg.y) or 0
  local r = math.min(200, math.max(1, math.floor(tonumber(msg.r) or 1)))
  local area = { { x - r, y - r }, { x + r, y + r } }
  local total, busy = 0, 0
  for _, e in pairs(surface.find_entities_filtered { area = area, type = "inserter" }) do
    total = total + 1
    if e.status == defines.entity_status.working or e.held_stack.valid_for_read then
      busy = busy + 1
    end
  end
  return { t = "census", id = msg.id, total = total, busy = busy }
end

local HANDLERS = { stop_machines = stop_machines, burst = burst, shot = shot_request, scene = scene, ["goto"] = goto_view, daytime = set_daytime, hands = hands, setup = play_setup, hold = hold, gui = view_gui, mark = mark, fast_replace = fast_replace_table, state = state, save = save_game, census = census }

script.on_event(defines.events.on_udp_packet_received, function(event)
  local ok, msg = pcall(helpers.json_to_table, event.payload)
  if not ok or type(msg) ~= "table" or not HANDLERS[msg.t] then
    return
  end
  local ok2, answer = pcall(HANDLERS[msg.t], msg, event)
  if not ok2 then
    answer = { t = "shot_error", id = msg.id, error = tostring(answer) }
  elseif answer == nil then
    return -- a shot waiting for its tick (on_tick replies), or an ignored burst
  end
  -- Sent by the server in multiplayer (instance 0), by the local game in single-player (as the bridge does).
  reply(event.source_port, game.is_multiplayer() and 0 or nil, answer)
end)

-- Throws the cliff explosives that are due (a setup entry's "blast_after").
local function throw_blasts()
  for i = #storage.blasts, 1, -1 do
    local b = storage.blasts[i]
    if game.tick >= b.tick then
      table.remove(storage.blasts, i)
      local at = b.position
      local surface = game.get_surface(b.surface)
      if surface then
        surface.create_entity { name = "cliff-explosives", position = { at.x, at.y + 1 }, target = at, speed = 0.3, force = "player" }
      end
    end
  end
end

-- Lays the floors that are due (a setup's tile entry with "after"), in the order the setup lists them.
local function lay_floors()
  local waiting = {}
  for _, f in ipairs(storage.floors) do
    if game.tick >= f.tick then
      lay_floor(f)
    else
      waiting[#waiting + 1] = f
    end
  end
  storage.floors = waiting
end

-- Without the bridge nobody reads the socket: read it here then.
script.on_event(defines.events.on_tick, function()
  local ok, err = pcall(hands_tick)
  if not ok then
    log("hands log failed: " .. tostring(err))
    hands_job = nil
  end
  burst_tick()
  if pending_shot and game.tick >= tonumber(pending_shot.msg.at) then
    local p = pending_shot
    pending_shot = nil
    local ok3, answer = pcall(shot, p.msg)
    if not ok3 then
      answer = { t = "shot_error", id = p.msg.id, error = tostring(answer) }
    end
    answered_shot = { id = p.msg.id, port = p.port, answer = answer }
    reply(p.port, game.is_multiplayer() and 0 or nil, answer)
  end
  if clear_cursor_at and game.tick >= clear_cursor_at then
    clear_cursor_at = nil
    local player = game.connected_players[1]
    if player then player.cursor_stack.clear() end
  end
  if storage.movers then tick_movers() end
  if storage.blasts then throw_blasts() end
  if storage.floors then lay_floors() end
  if storage.health_keep then keep_health() end
  if not script.active_mods["unleashed-bridge"] then
    pcall(helpers.recv_udp)
  end
end)
