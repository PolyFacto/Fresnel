-- Fails two seconds after starting: the error names this file and the line, and this script stops.
-- The others run on. Fix the line and save: it runs again, keeping its state.

local TICKS_BEFORE_FAILING = 120

local broken = {}

function broken.tick(state)
	state.ticks = (state.ticks or 0) + 1
	if state.ticks == TICKS_BEFORE_FAILING then
		local hole = nil
		print("the hole is", hole.name)
	end
end

return broken
