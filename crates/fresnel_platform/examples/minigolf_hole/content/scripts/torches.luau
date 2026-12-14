-- The torches (simulation): the ball lights a torch when it passes near it, through the torch's zone, and the torch
-- stays lit; all of them light up when the ball drops in the cup, and they go out when a new round starts. A beam, a
-- light shining on a place (the crypt's moon over the cup), is switched on the same way, through its zone. A lit
-- torch or beam carries the tag "lit": the presentation (`lights.luau`) gives it its light.
-- Edit and save while the demo runs.

local TORCH_TAG = "torch"
local BEAM_TAG = "beam"
-- What the ball switches on: torches and beams.
local SWITCHED_TAGS = { TORCH_TAG, BEAM_TAG }
local LIT_TAG = "lit"
local BALL_TAG = "ball"

local torches = {}

local function has_tag(entity, tag)
    return table.find(Tags[entity] or {}, tag) ~= nil
end

-- Lights `torch`, or puts it out.
local function set_lit(torch, is_lit)
    local tags = Tags[torch]
    local index = table.find(tags, LIT_TAG)
    if is_lit and not index then
        table.insert(tags, LIT_TAG)
        Tags[torch] = tags
    elseif not is_lit and index then
        table.remove(tags, index)
        Tags[torch] = tags
    end
end

-- Lights every torch and beam, or puts them out.
local function set_all_lit(is_lit)
    for _, tag in SWITCHED_TAGS do
        for _, light in world.tagged(tag) do
            set_lit(light, is_lit)
        end
    end
end

function torches.on_trigger_entered(state, event)
    local light = event.trigger
    if has_tag(light, LIT_TAG) or not has_tag(event.ball, BALL_TAG) then
        return
    end
    for _, tag in SWITCHED_TAGS do
        if has_tag(light, tag) then
            set_lit(light, true)
            print(`a {tag} lit`)
            return
        end
    end
end

-- Sent by the rules (`rules.luau`).
function torches.on_ball_holed(state, event)
    set_all_lit(true)
end

function torches.on_hole_started(state, event)
    set_all_lit(false)
end

return torches
