-- Client Monitor: observes lifecycle, frame and window events from the real
-- AIKA process and logs a compact summary.

local module = {}
local tick_count = 0

function module.on_enable()
    Events.on("client.startup", function()
        Logger.info("client.startup")
    end)

    Events.on("client.ready", function()
        Logger.info("AIKA pronto (client.ready)")
    end)

    Events.on("client.tick", function(event)
        tick_count = tick_count + 1
        if tick_count % 120 == 0 then
            Logger.info(string.format(
                "tick #%d frame=%d dt=%.1fms",
                tick_count, event.frame, event.delta_ms
            ))
        end
    end)

    Events.on("window.focus", function(event)
        Logger.info("window.focus msg=" .. tostring(event.message))
    end)

    Events.on("window.resize", function(event)
        Logger.info("window.resize lparam=" .. tostring(event.lparam))
    end)

    Events.on("window.close", function()
        Logger.info("window.close requested")
    end)
end

function module.on_disable()
end

return module
