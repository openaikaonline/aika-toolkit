-- Network Monitor: logs authorized traffic observed by the network
-- instrumentor (WSOCK32 IAT hooks). Each event carries the copied buffer
-- (up to 4096 bytes) in `data`; the hex dump below truncates to 64 bytes.

local module = {}

local function hexdump(bytes, limit)
    limit = limit or 64
    local out = {}
    local n = math.min(#bytes, limit)
    for i = 1, n do
        out[#out + 1] = string.format("%02X", string.byte(bytes, i))
    end
    local text = table.concat(out, " ")
    if #bytes > limit then
        text = text .. " ..."
    end
    return text
end

local function log_event(event, direction)
    Logger.info(string.format("net.%s dir=%s opcode=%s size=%s data=%s",
        event.id, direction, tostring(event.opcode), tostring(event.size),
        event.data and hexdump(event.data) or "(sem dados)"))
end

function module.on_enable()
    Events.on("net.connect", function(event) log_event(event, "send") end)
    Events.on("net.send", function(event) log_event(event, "send") end)
    Events.on("net.recv", function(event) log_event(event, "recv") end)
    Events.on("net.close", function(event) log_event(event, "send") end)
    -- Cadeia do clique: mensagem de UI -> acao -> HTTP (sem dados sensiveis).
    for _, id in ipairs({ "ui.message", "http.open_url", "http.send_request", "http.read" }) do
        Events.on(id, function(event)
            Logger.info(string.format("%s seq=%s source=%s %s", event.id,
                tostring(event.seq), tostring(event.source), tostring(event.text)))
        end)
    end
    Logger.info("network-monitor: inscrito em net.* e ui.message/http.*")
end

return module
