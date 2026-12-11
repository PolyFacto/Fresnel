-- The hole's rules (simulation): counts the strokes, and tells when a ball reaches the cup.
-- Edit and save while the demo runs: the count goes on from where it was.

local CUP_TAG = "cup"
local RESET_ACTION = "demo.reset"

local hole = {}

function hole.start(state)
    state.strokes = 0
end

function hole.tick(state)
    -- T puts the ball back on the tee (the demo's Rust code): a new round.
    if input.just_pressed(RESET_ACTION) then
        state.strokes = 0
        print("back on the tee")
    end
end

function hole.on_ball_shot(state, event)
    state.strokes += 1
    print(`stroke {state.strokes}`)
end

function hole.on_trigger_entered(state, event)
    if table.find(Tags[event.trigger] or {}, CUP_TAG) then
        print(`the ball reached the cup after {state.strokes} strokes`)
    end
end

return hole
