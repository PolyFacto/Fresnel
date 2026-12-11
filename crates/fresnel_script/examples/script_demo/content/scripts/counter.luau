-- Counts the seconds since it started, with a module's help.
-- Edit MESSAGE, or format.luau, and save: the script reloads, and the count goes on where it was.
-- Break it (delete a parenthesis) and save: the error names the line, and the previous version keeps running.

local format = require("./format")

local TICKS_PER_SECOND = 60
local MESSAGE = "running for"

local counter = {}

function counter.start(state)
	state.ticks = 0
	print("first die roll:", math.random(6), "(the same at every run: it comes from the game's seed)")
end

function counter.tick(state)
	state.ticks += 1
	if state.ticks % TICKS_PER_SECOND == 0 then
		print(MESSAGE, format.seconds(state.ticks // TICKS_PER_SECOND))
	end
end

return counter
