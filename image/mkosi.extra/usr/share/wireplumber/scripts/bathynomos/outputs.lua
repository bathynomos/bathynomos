-- Where the sound goes: to what is plugged into a jack, else to the display that
-- plays sound, else where WirePlumber alone would send it. It ranks the sinks of
-- sound cards by the number of their PCM, which puts those of displays under the
-- speakers of the console.
--
-- On PCs, only a display that is on has its output available: the driver of the
-- graphics chip tells of no other.

cutils = require ("common-utils")
nutils = require ("node-utils")
putils = require ("profile-utils")
log = Log.open_topic ("s-bathynomos")

-- Over every built-in output (1009 at most), and under the first output of USB
-- cards (1100 or more) and Bluetooth (1200, wireplumber.conf.d/50-bathynomos.conf), which
-- default-nodes/find-best-default-node then still prefers.
PRIORITY = 1010

PLUGGED = 2
DISPLAY = 1

-- What `route` leads to, if something is known to be at its other end: built-in
-- speakers, which nothing detects, never are.
function kindOf (route)
  if route.direction ~= "Output" or route.available ~= "yes" then
    return nil
  end
  -- A count, then keys and values in turn.
  local info = route.info or {}
  for i = 2, #info - 1, 2 do
    if info [i] == "port.type" and info [i + 1] == "hdmi" then
      return DISPLAY
    end
  end
  return PLUGGED
end

function kindOfNode (props, devices)
  local position = tonumber (props ["card.profile.device"])
  local device = position and devices:lookup {
    Constraint { "bound-id", "=", props ["device.id"], type = "gobject" }
  }
  if not device then
    return nil
  end
  for param in device:iterate_params ("Route") do
    local route = cutils.parseParam (param, "Route")
    if route and route.device == position then
      return kindOf (route)
    end
  end
  return nil
end

SimpleEventHook {
  name = "bathynomos/find-plugged-output",
  after = { "default-nodes/find-selected-default-node",
            "default-nodes/find-stored-default-node" },
  before = "default-nodes/find-best-default-node",
  interests = {
    EventInterest {
      Constraint { "event.type", "=", "select-default-node" },
      Constraint { "default-node.type", "=", "audio.sink" },
    },
  },
  execute = function (event)
    local nodes = event:get_data ("available-nodes")
    if event:get_data ("selected-node") or not nodes then
      return
    end

    local devices = event:get_source ():call ("get-object-manager", "device")
    local best, best_kind, best_ranking
    for _, props in ipairs (nodes:parse ()) do
      local kind = kindOfNode (props, devices)
      if kind and (best == nil or kind >= best_kind) then
        local ranking = nutils.get_node_ranking (props)
        if best == nil or kind > best_kind
            or nutils.compare_nodes (ranking, best_ranking) then
          best, best_kind, best_ranking = props ["node.name"], kind, ranking
        end
      end
    end

    if best then
      log:info ("the sound goes to " .. best)
      event:set_data ("selected-node", best)
      event:set_data ("selected-node-priority", PRIORITY)
    end
  end
}:register ()

-- A card whose outputs exclude each other has a profile for each: the one of what
-- is plugged into a jack, else of the display, before any other.
SimpleEventHook {
  name = "bathynomos/find-plugged-profile",
  after = { "device/find-stored-profile", "device/find-preferred-profile" },
  before = "device/find-best-profile",
  interests = {
    EventInterest {
      Constraint { "event.type", "=", "select-profile" },
    },
  },
  execute = function (event)
    local device = event:get_subject ()
    if event:get_data ("selected-profile")
        or device:get_property ("device.api") ~= "alsa" then
      return
    end

    local routes = {}
    local kinds = {}
    for param in device:iterate_params ("EnumRoute") do
      local route = cutils.parseParam (param, "EnumRoute")
      if route then
        local kind = kindOf (route)
        if kind then
          for _, index in ipairs (route.profiles or {}) do
            kinds [index] = math.max (kind, kinds [index] or 0)
          end
        end
        table.insert (routes, route)
      end
    end

    local scores = putils.buildOutputRouteScores (routes)
    local best
    for param in device:iterate_params ("EnumProfile") do
      local profile = cutils.parseParam (param, "EnumProfile")
      local kind = profile and kinds [profile.index]
      if kind and profile.name ~= "pro-audio" and (best == nil or kind > kinds [best.index]
          or kind == kinds [best.index]
          and putils.compareProfiles (profile, best, scores)) then
        best = profile
      end
    end

    if best then
      log:info (device, "the profile of what is plugged in is " .. best.name)
      event:set_data ("selected-profile", best)
    end
  end
}:register ()
