-- Network Monitor: logs authorized traffic observed by the network
-- instrumentor. Events only appear once the WSOCK32 instrumentation is
-- validated in the client (see docs/runtime/INSTRUMENTATION.md).

local module = {}

function module.on_enable()
    Events.on("net.connect", function(event)
        Logger.info("net.connect seq=" .. tostring(event.seq))
    end)

    Events.on("net.send", function(event)
        Logger.info(string.format("net.send opcode=%s size=%s",
            tostring(event.opcode), tostring(event.size)))
    end)

    Events.on("net.recv", function(event)
        Logger.info(string.format("net.recv opcode=%s size=%s",
            tostring(event.opcode), tostring(event.size)))
    end)

    Events.on("net.close", function()
        Logger.info("net.close")
    end)
end

return module
