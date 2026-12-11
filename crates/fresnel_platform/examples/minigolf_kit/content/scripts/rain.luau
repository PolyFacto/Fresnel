-- A rain of balls (simulation), to hear many sounds at once: B drops balls all over the hole, replacing the last
-- rain's. They roll and hit like the player's ball, and glow (`look.luau`); those that fall off the hole are removed.
-- Edit and save while the demo runs (how many, how high).

local RAIN_ACTION = "demo.rain"
local RAIN_TAG = "rain"
local BALLS = 16
-- The hole's tiles, by their centers: the lane north from the tee, then east to the cup, in meters.
local TILES = {
    vector.create(0, 0, 0),
    vector.create(0, 1, 0),
    vector.create(0, 2, 0),
    vector.create(0, 3, 0),
    vector.create(0, 4, 0),
    vector.create(0, 5, 0),
    vector.create(1, 5, 0),
    vector.create(2, 5, 0),
}
-- How far from a tile's center a ball drops, across, in meters, and from how high.
local SPREAD_M = 0.3
local LOWEST_M = 0.4
local HIGHEST_M = 1.2
-- Below this height, a ball has fallen off the hole.
local FALLEN_M = -1

local rain = {}

local function drops()
    for _, ball in world.tagged(RAIN_TAG) do
        world.despawn(ball)
    end
    for _ = 1, BALLS do
        local tile = TILES[math.random(#TILES)]
        local offset = vector.create(
            (math.random() * 2 - 1) * SPREAD_M,
            (math.random() * 2 - 1) * SPREAD_M,
            LOWEST_M + math.random() * (HIGHEST_M - LOWEST_M)
        )
        world.spawn({ Position = tile + offset, Ball = {}, Tags = { RAIN_TAG } })
    end
end

function rain.tick(state)
    if input.just_pressed(RAIN_ACTION) then
        drops()
    end
    for _, ball in world.tagged(RAIN_TAG) do
        if Position[ball].z < FALLEN_M then
            world.despawn(ball)
        end
    end
end

return rain
