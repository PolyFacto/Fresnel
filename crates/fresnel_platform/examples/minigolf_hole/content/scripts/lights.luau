-- The hole's lights (presentation): what the screen shows of the dark, never the simulation. The ball's light and
-- glow; each torch's light, fading in once the simulation lit it (`torches.luau`) and flickering, and the glow of
-- its lantern, an ember while it is out; each beam's light (a spot light), fading in once lit, steady; the flag's
-- light over the cup, brighter once the ball is in.
-- The scene owns the torches', the lanterns', the beams' and the flag's lights: their color, range and shadows are the
-- scene's, and this script only scales their brightness (`scene_values.luau`, the kit's). A torch's light in the scene
-- is the torch lit, a lantern's glow the lantern lit, a beam's light the beam lit, the flag's light the flag before the
-- ball is in.
-- Edit and save while the demo runs: the lights take the new values at once.

local scene_values = require("./scene_values")

-- The ball, spawned by the game rather than placed in the scene: a candle's worth of warm light around it, its rails'
-- shadows cast; how bright its disc glows (cd/m²).
local BALL_LIGHT = { color = vector.create(1, 0.85, 0.65), intensity_lm = 15, range_m = 1.5, casts_shadows = true }
local BALL_GLOW_NITS = 30

-- How long a torch or a beam takes to light up and to go out, in seconds.
local LIGHT_UP_SECS = 1.2
local GO_OUT_SECS = 0.4
-- Its flicker: how far its brightness strays, as a share, and how often it changes course, in seconds.
local FLICKER = 0.15
local FLICKER_SECS = 0.09
-- Its lantern's glow while out, an ember that shows in the dark: a share of its glow lit.
local EMBER = 0.025

-- How much brighter the flag's light grows once the ball is in, and in how long, in seconds.
local FLAG_HOLED = 10
local FLAG_SECS = 0.8

local BALL_TAG = "ball"
local TORCH_TAG = "torch"
local BEAM_TAG = "beam"
local LIT_TAG = "lit"
local LANTERN_TAG = "lantern"
local FLAG_TAG = "flag"

local lights = {}

function lights.start(state)
    state.levels = {} -- each torch's and beam's brightness, from 0 (out) to 1 (lit)
    state.flickers = {} -- each torch's flicker: where it is, where it goes
    state.lanterns = {} -- each torch's lantern
    state.flag = 1 -- the flag's brightness, a factor of the scene's
end

-- `now` moved towards `target` by at most `step`.
local function approach(now, target, step)
    if now < target then
        return math.min(target, now + step)
    end
    return math.max(target, now - step)
end

-- The lantern nearest `torch`, on the ground.
local function nearest_lantern(torch)
    local at = Position[torch]
    local nearest, nearest_m = nil, math.huge
    for _, lantern in world.tagged(LANTERN_TAG) do
        local offset = Position[lantern] - at
        local distance_m = vector.magnitude(vector.create(offset.x, offset.y, 0))
        if distance_m < nearest_m then
            nearest, nearest_m = lantern, distance_m
        end
    end
    return nearest
end

-- The flicker of `torch` for this frame: a share of its brightness, wandering around 1.
local function flicker(state, torch, frame_secs)
    local wander = state.flickers[torch] or { now = 1, target = 1 }
    state.flickers[torch] = wander
    if wander.now == wander.target then
        wander.target = 1 + (math.random() * 2 - 1) * FLICKER
    end
    wander.now = approach(wander.now, wander.target, 2 * FLICKER * frame_secs / FLICKER_SECS)
    return wander.now
end

-- The brightness of `light`, a torch or a beam, for this frame: from 0 (out) to 1 (lit), moving towards the
-- simulation's state.
local function level(state, light, frame_secs)
    local is_lit = table.find(Tags[light] or {}, LIT_TAG) ~= nil
    local step = frame_secs / (if is_lit then LIGHT_UP_SECS else GO_OUT_SECS)
    local now = approach(state.levels[light] or 0, if is_lit then 1 else 0, step)
    state.levels[light] = now
    return now
end

local function light_torch(state, torch, frame_secs)
    local brightness = level(state, torch, frame_secs) * flicker(state, torch, frame_secs)
    scene_values.scale(state, PointLight, torch, "intensity_lm", brightness)
    local lantern = state.lanterns[torch] or nearest_lantern(torch)
    state.lanterns[torch] = lantern
    if lantern and AnimatedSprite[lantern] then
        scene_values.scale(state, AnimatedSprite, lantern, "emission_nits", EMBER + (1 - EMBER) * brightness)
    end
end

function lights.tick(state)
    local frame_secs = time.frame_secs()
    for _, ball in world.tagged(BALL_TAG) do
        PointLight[ball] = BALL_LIGHT
        if Sprite[ball] then
            Sprite[ball].emission_nits = BALL_GLOW_NITS
        end
    end
    for _, torch in world.tagged(TORCH_TAG) do
        light_torch(state, torch, frame_secs)
    end
    for _, beam in world.tagged(BEAM_TAG) do
        scene_values.scale(state, SpotLight, beam, "intensity_lm", level(state, beam, frame_secs))
    end
    local card = world.query("Scorecard")[1]
    local target = if card and Scorecard[card].is_holed then FLAG_HOLED else 1
    state.flag = approach(state.flag, target, (FLAG_HOLED - 1) * frame_secs / FLAG_SECS)
    for _, flag in world.tagged(FLAG_TAG) do
        scene_values.scale(state, PointLight, flag, "intensity_lm", state.flag)
    end
end

return lights
