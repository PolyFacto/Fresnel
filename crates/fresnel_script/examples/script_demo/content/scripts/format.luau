-- A module: counter.luau requires it. Saving it reloads counter.luau.

local format = {}

function format.seconds(seconds: number): string
	return `{seconds} s`
end

return format
