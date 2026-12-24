-- session-report: aggregates observed runtime events into periodic log lines.
-- Reads only documented APIs (Events, Logger, Runtime, Diagnostics). No
-- credentials or personal data are logged.

local module = {}

local WATCHED = {
  "client.startup", "client.ready", "client.tick", "client.shutdown",
  "frame.present", "window.message", "window.focus", "window.resize", "window.close",
  "ui.message", "input.key", "input.key_down", "input.key_up", "input.mouse",
  "net.connect", "net.send", "net.recv", "net.close", "net.protocol_issue",
  "http.open_url", "http.send_request", "http.read",
  "runtime.backpressure", "runtime.start", "runtime.shutdown",
}

local counts = {}
local ticks = 0
local frames = 0

local function table_brief(fn)
  local ok, value = pcall(fn)
  if not ok then
    return "error"
  end
  if type(value) ~= "table" then
    return tostring(value)
  end
  local parts = {}
  for key, v in pairs(value) do
    if type(v) ~= "table" then
      parts[#parts + 1] = tostring(key) .. "=" .. tostring(v)
    end
  end
  table.sort(parts)
  return table.concat(parts, ",")
end

local function event_brief()
  local parts = {}
  for name, n in pairs(counts) do
    parts[#parts + 1] = name .. "=" .. tostring(n)
  end
  table.sort(parts)
  if #parts == 0 then
    return "(none yet)"
  end
  return table.concat(parts, " ")
end

local function report(tag)
  local status = table_brief(Runtime.get_status)
  Logger.info(string.format(
    "report[%s] ticks=%d frames=%d | %s | mem: %s | stats: %s | events: %s",
    tag, ticks, frames, status,
    table_brief(Diagnostics.memory_usage),
    table_brief(Diagnostics.event_stats),
    event_brief()))
end

function module.on_load()
  for _, name in ipairs(WATCHED) do
    Events.on(name, function()
      counts[name] = (counts[name] or 0) + 1
      if name == "client.tick" then
        ticks = ticks + 1
        if ticks % 300 == 0 then
          report("periodic")
        end
      elseif name == "frame.present" then
        frames = frames + 1
      end
    end)
  end
  Logger.info("session-report: observing " .. tostring(#WATCHED) .. " event ids")
end

function module.on_unload()
  report("unload")
end

return module
