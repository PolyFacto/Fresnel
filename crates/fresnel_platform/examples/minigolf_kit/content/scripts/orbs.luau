-- Orbs patrolling the lane (simulation): spawned by the script, moved at each tick, the same on every machine.
-- O adds one. Edit and save while the demo runs (the speed, the reach, the height): the orbs move on with the new
-- values.

-- The middle of the lane, from the tee to the turn, and how far along it the orbs go each way, in meters.
local MIDDLE = vector.create(0, 2, 0.3)
local REACH_M = 2.6
local ROUNDS_PER_SEC = 0.1
local FIRST_ORBS = 3
local ORB_TAG = "orb"
local ADD_ACTION = "demo.add_orb"

local orbs = {}

local function spawn_orb(state)
    table.insert(state.orbs, world.spawn({ Position = MIDDLE, Tags = { ORB_TAG } }))
end

function orbs.start(state)
    state.orbs = {}
    for _ = 1, FIRST_ORBS do
        spawn_orb(state)
    end
end

function orbs.tick(state)
    if input.just_pressed(ADD_ACTION) then
        spawn_orb(state)
    end
    local rounds = time.tick() * time.step_secs() * ROUNDS_PER_SEC
    for index, orb in state.orbs do
        local angle = 2 * math.pi * (rounds + index / #state.orbs)
        Position[orb] = MIDDLE + vector.create(0, math.sin(angle), 0) * REACH_M
    end
end

return orbs
