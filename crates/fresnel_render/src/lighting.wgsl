// The lighting pass: lights each opaque pixel of the sprites, from what the opaque pass wrote
// into the buffers of the lighting (`lighting.rs`), into the HDR target. The vertex shader that
// covers the target, `fullscreen.wgsl`, and the PBR model, `pbr.wgsl`, are put before this
// source.

@group(0) @binding(0) var<uniform> ambient: Ambient;
// The linear colours of the images of the opaque pixels, of alpha 1 where an opaque pixel is
// drawn and 0 elsewhere.
@group(0) @binding(1) var albedo_buffer: texture_2d<f32>;
// Their normals, in the space of the camera, encoded as in a normal map.
@group(0) @binding(2) var normal_buffer: texture_2d<f32>;
// Their ambient occlusion, roughness and metallic.
@group(0) @binding(3) var orm_buffer: texture_2d<f32>;

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = vec2<i32>(position.xy);
    let albedo = textureLoad(albedo_buffer, texel, 0);
    // No opaque pixel here: the background the pass is cleared to stays.
    if albedo.a == 0.0 {
        discard;
    }
    let normal = decode_normal(textureLoad(normal_buffer, texel, 0).rgb);
    let orm = textureLoad(orm_buffer, texel, 0).rgb;
    return vec4<f32>(ambient_light(ambient, albedo.rgb, normal, orm), 1.0);
}
