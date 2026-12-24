-- render-monitor: aggregates D3D9 frame.present events and reports once per
-- reporting window. Never logs per frame (high frequency).

local module = {}

local presents = 0
local ticks = 0
local last_report = 0

local function report()
  local status = Runtime.get_status()
  Logger.info(string.format(
    "render: presents=%d (+%d since last) ticks=%d observers=%s",
    presents, presents - last_report, ticks, tostring(status.observers)))
  last_report = presents
end

function module.on_load()
  Events.on("frame.present", function()
    presents = presents + 1
  end)
  Events.on("client.tick", function()
    ticks = ticks + 1
    if ticks % 300 == 0 then
      report()
    end
  end)
  Logger.info("render-monitor: observing frame.present")
end

function module.on_unload()
  report()
end

return module
