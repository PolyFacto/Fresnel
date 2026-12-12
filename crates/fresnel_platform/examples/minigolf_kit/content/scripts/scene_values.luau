-- The scene's values, animated (a module, presentation): the scene owns what is placed, a script only animates it.
-- `scale` shows a share of the value the scene gave a field, a torch's brightness, a lantern's glow, never a value of
-- the script's own: what is set in the editor plays as set. Used by the kit's and the hole's scripts, the hole's
-- content mounting the kit's (docs/architecture/scripting.md).
--
-- The scene's value is read the first time, then again whenever the field no longer holds what `scale` last wrote
-- there: something else changed it, the scene's file reloaded.

local scene_values = {}

-- Sets `component[entity][field]` to `factor` times the scene's value: `scale(state, PointLight, torch,
-- "intensity_lm", 0.5)` shows the torch at half the brightness the scene gave it. `state` is the calling script's.
function scene_values.scale(state, component, entity, field, factor)
    state.scene_values = state.scene_values or {}
    local by_component = state.scene_values[component] or {}
    state.scene_values[component] = by_component
    local by_entity = by_component[entity] or {}
    by_component[entity] = by_entity
    local view = component[entity]
    local known = by_entity[field]
    if not known or view[field] ~= known.written then
        known = { scene = view[field] }
        by_entity[field] = known
    end
    view[field] = known.scene * factor
    -- Read back as the component keeps it (32-bit), to compare with what the next frame finds.
    known.written = view[field]
end

return scene_values
