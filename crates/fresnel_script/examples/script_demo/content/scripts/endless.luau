-- Enters an endless loop three seconds after starting: the engine stops it after a quarter of a second, names
-- the line, and the game runs on. Remove the loop and save: it runs again.

local TICKS_BEFORE_LOOPING = 180

local endless = {}

function endless.tick(state)
	state.ticks = (state.ticks or 0) + 1
	if state.ticks == TICKS_BEFORE_LOOPING then
		while true do
		end
	end
end

return endless
