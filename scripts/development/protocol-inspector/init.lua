-- Protocol Inspector: dumps the runtime event catalog with class and
-- stability so scripts know exactly which events exist.

local module = {}

function module.on_enable()
    local catalog = Events.catalog()
    Logger.info(string.format("event catalog: %d entries", #catalog))
    for _, entry in ipairs(catalog) do
        Logger.info(string.format(
            "  %-22s v%d  %-8s %s",
            entry.id, entry.version, entry.class, entry.stability
        ))
    end
end

return module
