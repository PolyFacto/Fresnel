-- The hole's sounds (presentation): every ball rolls, hits and drops into the cup with sounds placed where it is,
-- heard from where the camera looks; a calm music plays all along. The simulation never plays a sound: its events reach this script, which plays
-- them. Edit and save while the demo runs (the volumes, the speeds, the sounds of each surface): the next sounds
-- take the new values.

-- The rolling loop of each surface the ball rolls on, and the sound of hitting it.
local ROLLS = {
    felt = "sounds/roll_felt.wav",
    wood = "sounds/roll_wood.wav",
    stone = "sounds/roll_wood.wav",
}
local HITS = {
    felt = "sounds/hit_felt.wav",
    wood = "sounds/hit_wood.wav",
    stone = "sounds/hit_stone.wav",
}
local PUTT = "sounds/putt.wav"
local CUP = "sounds/cup.wav"
local BUS = "SFX"
local MUSIC = "sounds/music.wav"
local MUSIC_BUS = "Music"
-- The music is heard everywhere, quietly, under the hole's sounds; it fades in over a few seconds.
local MUSIC_VOLUME = 0.35
local MUSIC_FADE_IN_SECS = 4

-- Rolling: silent when still, loudest and highest from this speed on, in meters per second.
local ROLL_FULL_SPEED_M_PER_S = 2
-- Far below the hits: the roll plays all along, the hits only for an instant, so the same volume sounds much louder.
local ROLL_VOLUME = 0.03
local ROLL_SLOW_PITCH = 0.6
local ROLL_FAST_PITCH = 1.5
-- How long the rolling sound takes to follow the ball's speed, and to fade out when it comes to rest, in seconds.
local ROLL_SMOOTHING_SECS = 0.05
local ROLL_FADE_SECS = 0.15
-- Hits: loudest from this speed into the surface on, in meters per second.
local HIT_FULL_SPEED_M_PER_S = 2.5
local HIT_VOLUME = 1
-- Harder hits ring a little higher.
local HIT_SOFT_PITCH = 0.9
local HIT_HARD_PITCH = 1.1
local PUTT_VOLUME = 0.8
local CUP_VOLUME = 1
-- What matters most when too many sounds play at once (0 to 255): the cup and the putt, then the hardest hits, then
-- the rolling.
local CUP_PRIORITY = 230
local PUTT_PRIORITY = 200
local HIT_PRIORITY = 100
local HIT_PRIORITY_RANGE = 90
local ROLL_PRIORITY = 60
-- Sounds play at full volume within this distance of the listener, and fade beyond, in meters.
local NEAR_M = 3
local FAR_M = 30
-- A ball whose center sinks below this height is in the cup, in meters: the felt is at 0.1 m.
local SUNK_Z_M = 0.09
local CUP_TAG = "cup"

local sounds = {}

function sounds.start(state)
    state.rolls = {} -- each ball's rolling sound: { voice, path }
    state.in_cup = {} -- each ball in a cup's zone: the zone, and whether it sank already
    for _, paths in { ROLLS, HITS, { PUTT, CUP, MUSIC } } do
        for _, path in paths do
            audio.load(path)
        end
    end
end

local function placed(at, volume, priority)
    return { at = at, volume = volume, priority = priority, bus = BUS, near_m = NEAR_M, far_m = FAR_M }
end

local function stop_roll(state, ball)
    local roll = state.rolls[ball]
    if roll then
        audio.stop(roll.voice, ROLL_FADE_SECS)
        state.rolls[ball] = nil
    end
end

-- The ball's rolling sound follows it, as loud and as high as it is fast, of the surface it rolls on.
local function roll(state, ball)
    local moving = Ball[ball]
    local path = moving.ground and ROLLS[moving.ground]
    local current = state.rolls[ball]
    if moving.is_at_rest or (current and (not audio.is_playing(current.voice) or (path and path ~= current.path))) then
        stop_roll(state, ball)
        current = nil
    end
    if moving.is_at_rest then
        return
    end
    if not current and path then
        local options = placed(ball, 0, ROLL_PRIORITY)
        options.looping = true
        local voice = audio.play(path, options)
        if voice then
            current = { voice = voice, path = path }
            state.rolls[ball] = current
        end
    end
    if current then
        local amount = math.min(vector.magnitude(moving.velocity) / ROLL_FULL_SPEED_M_PER_S, 1)
        -- Silent in the air, between two bounces.
        -- Squared: a slow roll fades out well before the ball stops, as a real one does.
        local volume = if moving.ground then ROLL_VOLUME * amount * amount else 0
        audio.set_volume(current.voice, volume, ROLL_SMOOTHING_SECS)
        audio.set_pitch(current.voice, ROLL_SLOW_PITCH + (ROLL_FAST_PITCH - ROLL_SLOW_PITCH) * amount, ROLL_SMOOTHING_SECS)
    end
end

-- A ball sinking in a cup's zone drops in the cup: once, until it leaves the zone.
local function drop(state, ball)
    local cup = state.in_cup[ball]
    if cup and not cup.sunk and Position[ball] and Position[ball].z < SUNK_Z_M then
        cup.sunk = true
        audio.play(CUP, placed(cup.zone, CUP_VOLUME, CUP_PRIORITY))
    end
end

-- Once loaded, the music starts, then loops until the demo ends.
local function music(state)
    if not state.music then
        state.music = audio.play(MUSIC, {
            bus = MUSIC_BUS,
            volume = MUSIC_VOLUME,
            looping = true,
            fade_in_secs = MUSIC_FADE_IN_SECS,
            priority = 255,
        })
    end
end

function sounds.tick(state)
    music(state)
    for _, ball in world.query("Ball") do
        roll(state, ball)
        drop(state, ball)
    end
    -- A ball despawned, or taken out of play (the hole's rules take the ball in the cup out), rolls no more.
    for ball in state.rolls do
        if not Ball[ball] then
            stop_roll(state, ball)
        end
    end
end

function sounds.on_ball_shot(state, event)
    audio.play(PUTT, placed(event.ball, PUTT_VOLUME, PUTT_PRIORITY))
end

-- As loud as the ball hit the surface, where it hit it.
function sounds.on_ball_contact(state, event)
    local path = HITS[event.surface]
    local at = Position[event.ball]
    if not path or not at then
        return
    end
    local strength = math.min(event.impact_speed_m_per_s / HIT_FULL_SPEED_M_PER_S, 1)
    local options = placed(at, HIT_VOLUME * strength, HIT_PRIORITY + HIT_PRIORITY_RANGE * strength)
    options.pitch = HIT_SOFT_PITCH + (HIT_HARD_PITCH - HIT_SOFT_PITCH) * strength
    audio.play(path, options)
end

function sounds.on_trigger_entered(state, event)
    if table.find(Tags[event.trigger] or {}, CUP_TAG) then
        state.in_cup[event.ball] = { zone = event.trigger, sunk = false }
    end
end

function sounds.on_trigger_left(state, event)
    local cup = state.in_cup[event.ball]
    if cup and cup.zone == event.trigger then
        state.in_cup[event.ball] = nil
    end
end

return sounds
