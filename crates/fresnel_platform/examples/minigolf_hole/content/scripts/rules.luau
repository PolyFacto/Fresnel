-- The hole's rules (simulation): the ball starts on the tee; each shot is a stroke; a ball that leaves the course
-- comes back where it was shot from, a stroke added; the ball coming to rest in the cup ends the hole, out of play;
-- Enter or Start starts again. The scorecard (a component the demo shows) holds the round.
-- Edit and save while the demo runs: the round goes on from where it was, with the new values.

local PAR = 4
-- Strokes added when the ball leaves the course.
local OUT_PENALTY = 1
-- Below this height, in meters, the ball has left the course: the pieces stand from 0 up.
local OUT_BELOW_M = -0.3
-- A ball whose center rests below this height, in meters, is in the cup: the felt is at 0.1 m, a resting ball's
-- center 2 cm above it.
local SUNK_BELOW_M = 0.09
local BALL_TAG = "ball"
local TEE_TAG = "tee"
local CUP_TAG = "cup"
local RESTART_ACTION = "hole.restart"

local rules = {}

local function has_tag(entity, tag)
    return table.find(Tags[entity] or {}, tag) ~= nil
end

local function player_ball()
    return world.tagged(BALL_TAG)[1]
end

-- Puts the ball on the tee, back in play, for a new round; false until the hole's scene has spawned.
local function tee_off(state, ball)
    local tee = world.tagged(TEE_TAG)[1]
    if not tee then
        return false
    end
    if not Ball[ball] then
        Ball[ball] = {}
    end
    Position.teleport(ball, Position[tee])
    Ball.set_velocity(ball, vector.zero)
    state.shot_from = Position[tee]
    state.strokes = 0
    state.is_holed = false
    state.is_in_cup = false
    events.send("hole_started", {})
    return true
end

-- Brings the ball back where it was shot from, still.
local function back_to_shot(state, ball)
    Position.teleport(ball, state.shot_from)
    Ball.set_velocity(ball, vector.zero)
end

function rules.start(state)
    state.is_teed = false
    state.strokes = 0
    state.is_holed = false
    state.is_in_cup = false
end

function rules.tick(state)
    local ball = player_ball()
    if not ball then
        return
    end
    if not state.is_teed or input.just_pressed(RESTART_ACTION) then
        state.is_teed = tee_off(state, ball)
    elseif Ball[ball] and Position[ball].z < OUT_BELOW_M then
        state.strokes += OUT_PENALTY
        print(`out of the course: back where it was shot from, {OUT_PENALTY} stroke added`)
        back_to_shot(state, ball)
    end
    local card = world.query("Scorecard")[1]
    if card then
        local scorecard = Scorecard[card]
        scorecard.strokes = state.strokes
        scorecard.par = PAR
        scorecard.is_holed = state.is_holed
    end
end

function rules.on_ball_shot(state, event)
    if event.ball == player_ball() then
        state.strokes += 1
    end
end

function rules.on_ball_rest(state, event)
    local ball = event.ball
    if ball ~= player_ball() then
        return
    end
    if state.is_in_cup and Position[ball].z < SUNK_BELOW_M then
        state.is_holed = true
        -- Out of play: it stays in the cup, and can no longer be shot.
        Ball[ball] = nil
        events.send("ball_holed", {})
        print(`in the cup, strokes: {state.strokes}, par: {PAR}`)
    else
        state.shot_from = Position[ball]
    end
end

function rules.on_trigger_entered(state, event)
    if has_tag(event.trigger, CUP_TAG) and event.ball == player_ball() then
        state.is_in_cup = true
    end
end

function rules.on_trigger_left(state, event)
    if has_tag(event.trigger, CUP_TAG) and event.ball == player_ball() then
        state.is_in_cup = false
    end
end

return rules
