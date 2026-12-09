// The octahedral mapping of unit directions to two values in [0, 1] (docs/asset-pipeline.md#gpu-compression):
// how packed sprites store their normals, and how the G-buffer keeps them (`gbuffer.rs`). Every direction has a
// place, those facing down included.

// The sign of each component of `v`, 0 counting as positive.
fn sign_not_zero(v: vec2<f32>) -> vec2<f32> {
    return select(vec2<f32>(-1.0), vec2<f32>(1.0), v >= vec2<f32>(0.0));
}

// The two values of the unit direction `n`.
fn octahedral_encode(n: vec3<f32>) -> vec2<f32> {
    let folded = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    let unfolded = select(folded, (1.0 - abs(folded.yx)) * sign_not_zero(folded), n.z < 0.0);
    return unfolded * 0.5 + 0.5;
}

// The unit direction of the two values `e`.
fn octahedral_decode(e: vec2<f32>) -> vec3<f32> {
    let f = e * 2.0 - 1.0;
    var n = vec3<f32>(f, 1.0 - abs(f.x) - abs(f.y));
    let t = max(-n.z, 0.0);
    n.x -= t * sign_not_zero(n.xy).x;
    n.y -= t * sign_not_zero(n.xy).y;
    return normalize(n);
}
