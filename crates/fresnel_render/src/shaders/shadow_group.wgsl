// The settings and textures of a pass of the shadows (`shadow_pass.rs`): group 2, the settings at binding 0, the
// pass's own textures from binding 1 on. Follows `shadow_settings.wgsl`.

@group(2) @binding(0)
var<uniform> shadow: ShadowSettings;
