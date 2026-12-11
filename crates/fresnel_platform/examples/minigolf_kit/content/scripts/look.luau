-- The demo's look (presentation): what only the screen shows, never the simulation. Gives the orbs and the rain's
-- balls their light, and L sets a lamp down where the ball stands. Edit and save while the demo runs: new orbs and lamps take the new
-- values.

local ORB_LIGHT = { color = vector.create(0.2, 0.45, 1), intensity_lm = 80, range_m = 1.2 }
local RAIN_LIGHT = { color = vector.create(1, 0.85, 0.65), intensity_lm = 5, range_m = 0.5 }
local LAMP_LIGHT = { color = vector.create(1, 0.4, 0.1), intensity_lm = 50, range_m = 1 }
local LAMP_HEIGHT_M = 0.25
local LAMP_ACTION = "demo.lamp"

local look = {}

function look.tick(state)
    for _, orb in world.tagged("orb") do
        if not PointLight[orb] then
            PointLight[orb] = ORB_LIGHT
        end
    end
    for _, ball in world.tagged("rain") do
        if not PointLight[ball] then
            PointLight[ball] = RAIN_LIGHT
        end
    end
    if input.just_pressed(LAMP_ACTION) then
        local ball = world.tagged("ball")[1]
        if ball then
            world.spawn({
                Position = Position[ball] + vector.create(0, 0, LAMP_HEIGHT_M),
                PointLight = LAMP_LIGHT,
                Tags = { "lamp" },
            })
        end
    end
end

return look
