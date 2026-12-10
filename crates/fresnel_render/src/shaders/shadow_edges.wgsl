// Where the shadows' filters stop (`shadow_blur.wgsl`, `shadow_mask.wgsl`): how much two pixels show the same
// surface, from their depths, and from their normals too where the blur, at the shadows' resolution, can afford
// reading them. Follows `shadow_settings.wgsl`.

// Meters apart in depth over which two pixels no longer show the same surface: more than a slanted floor's depth
// changes over the filters' reach, less than what stands apart (a pillar and the floor behind it).
const SAME_DEPTH_M: f32 = 0.3;
// How sharply the weight falls as normals turn apart: the cosine between them to this power.
const NORMAL_SHARPNESS: f32 = 8.0;

// From 0, different surfaces, to 1, the same, for pixels of `depth` and of `other_depth`, by their depths alone.
fn depth_similarity(depth: f32, other_depth: f32) -> f32 {
    let apart_m = abs(other_depth - depth) / shadow.depth_per_meter;
    return saturate(1.0 - apart_m / SAME_DEPTH_M);
}

// From 0, different surfaces, to 1, the same, for pixels of `depth` and `normal` and of `other_depth` and
// `other_normal`: what the blur weighs a neighbor by.
fn surface_similarity(depth: f32, normal: vec3<f32>, other_depth: f32, other_normal: vec3<f32>) -> f32 {
    let normal_weight = pow(saturate(dot(normal, other_normal)), NORMAL_SHARPNESS);
    return depth_similarity(depth, other_depth) * normal_weight;
}
