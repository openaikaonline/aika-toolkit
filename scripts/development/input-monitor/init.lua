-- input-monitor: aggregates observed input/window/UI events and reports once
-- per window. Rare lifecycle events are logged immediately; high-frequency
-- ones are only counted.

local module = {}

local counts = {}
local ticks = 0

local function bump(name)
  counts[name] = (counts[name] or 0) + 1
end

local function summary()
  local parts = {}
  for name, n in pairs(counts) do
    parts[#parts + 1] = name .. "=" .. tostring(n)
  end
  table.sort(parts)
  Logger.info("input: " .. (#parts > 0 and table.concat(parts, " ") or "(none)"))
end

function module.on_load()
  for _, name in ipairs({ "input.key", "input.key_down", "input.key_up", "input.mouse",
    "window.message", "ui.message" }) do
    Events.on(name, function()
      bump(name)
    end)
  end
  Events.on("window.focus", function()
    bump("window.focus")
    Logger.info("input: window.focus")
  end)
  Events.on("window.resize", function()
    bump("window.resize")
  end)
  Events.on("window.close", function()
    bump("window.close")
    Logger.info("input: window.close")
  end)
  Events.on("client.tick", function()
    ticks = ticks + 1
    if ticks % 300 == 0 then
      summary()
    end
  end)
  Logger.info("input-monitor: observing input/window/ui events")
end

function module.on_unload()
  summary()
end

return module
