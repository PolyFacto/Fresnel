-- The cup's zone (presentation), attached to the zone's entity in the hole's scene: its torches light up while a
-- ball is in the zone, and dim when none is. Edit and save while the demo runs (the brightness, the fade).

local LIT_LM = 250
local FADE_SECS = 0.6
local TORCH_TAG = "torch"

local zone = {}

function zone.start(state)
    state.balls = 0
end

function zone.on_trigger_entered(state, event)
    state.balls += 1
end

function zone.on_trigger_left(state, event)
    state.balls = math.max(0, state.balls - 1)
end

function zone.tick(state)
    local target = if state.balls > 0 then LIT_LM else 0
    local step = LIT_LM / FADE_SECS * time.frame_secs()
    for _, torch in world.tagged(TORCH_TAG) do
        local light = PointLight[torch]
        local now = light.intensity_lm
        light.intensity_lm = if now < target then math.min(target, now + step) else math.max(target, now - step)
    end
end

return zone
