-- Event demo module for the AIKA Runtime.
-- Logs a summary every 60 ticks and echoes custom ping events.

local tick_count = 0

Events.on("client.tick", function(event)
    tick_count = tick_count + 1
    if tick_count % 60 == 0 then
        Logger.info(string.format(
            "tick #%d frame=%d dt=%.1fms",
            tick_count, event.frame, event.delta_ms
        ))
    end
end)

Events.on("demo.ping", function(event)
    Logger.info("ping received: " .. tostring(event.text))
end)

Logger.info("event_demo module loaded")
