-- Runtime Diagnostics: periodic snapshot of memory, event counters and
-- runtime status.

local module = {}
local frames = 0

function module.on_enable()
    Events.on("client.tick", function()
        frames = frames + 1
        if frames % 600 ~= 0 then
            return
        end
        local memory = Diagnostics.memory_usage()
        local stats = Diagnostics.event_stats()
        local status = Runtime.get_status()
        Logger.info(string.format(
            "diag: lua=%dKB/%dKB events=%d dispatched=%d callbacks=%d errors=%d observers=%d",
            math.floor(memory.used_bytes / 1024),
            math.floor(memory.limit_bytes / 1024),
            stats.published, stats.dispatched, stats.callbacks, stats.errors,
            status.observers
        ))
    end)
end

return module
