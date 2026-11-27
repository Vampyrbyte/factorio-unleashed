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

script.on_event(defines.events.on_udp_packet_received, function(event)
  local ok, msg = pcall(helpers.json_to_table, event.payload)
  if not ok or type(msg) ~= "table" or msg.t ~= "shot" then
    return
  end
  local ok2, answer = pcall(shot, msg, event)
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
