-- The cup's zone (presentation), attached to the zone's entity in the hole's scene: its torches light up while a
-- ball is in the zone, and dim when none is. The scene owns the torches' lights: each one's intensity there is the
-- torch lit, which this script scales (`scene_values.luau`). Edit and save while the demo runs (the fade).

local scene_values = require("./scene_values")

local FADE_SECS = 0.6
local TORCH_TAG = "torch"

local zone = {}

function zone.start(state)
    state.balls = 0
    state.level = 0 -- the torches' brightness, from 0 (out) to 1 (lit)
end

function zone.on_trigger_entered(state, event)
    state.balls += 1
end

function zone.on_trigger_left(state, event)
    state.balls = math.max(0, state.balls - 1)
end

function zone.tick(state)
    local target = if state.balls > 0 then 1 else 0
    local step = time.frame_secs() / FADE_SECS
    state.level = if state.level < target
        then math.min(target, state.level + step)
        else math.max(target, state.level - step)
    for _, torch in world.tagged(TORCH_TAG) do
        scene_values.scale(state, PointLight, torch, "intensity_lm", state.level)
    end
end

return zone
