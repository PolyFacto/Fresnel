//! The fog's noise (ADR 0082): Perlin's gradient noise in 3D, as Blender's *Noise Texture* draws it, made once at
//! startup into a small texture that tiles space, which `shaders/fog_density.wgsl` reads an octave at a time, a
//! filtered lookup each: nine times cheaper for the lighting at Low than computing the noise in the shader
//! (docs/performance.md).

use fresnel_core::math::{IVec3, UVec3, Vec3};
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    AddressMode, BindGroupEntry, BindGroupLayoutEntry, BindingResource, BindingType, Device,
    Extent3d, FilterMode, MipmapFilterMode, Queue, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderStages, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
};

/// Cells of the noise's lattice across the texture, along each axis (`NOISE_CELLS` in `shaders/fog_density.wgsl`):
/// the noise repeats every this many cells. The shader turns each octave and moves it apart from the others, so that
/// their sum does not repeat.
pub(crate) const NOISE_CELLS: u32 = 8;
/// Texels across a cell of the lattice, along each axis: enough for its filtered lookups to follow the noise's
/// curves smoothly.
const TEXELS_PER_CELL: u32 = 8;
/// Texels across the texture, along each axis.
const NOISE_TEXELS: u32 = NOISE_CELLS * TEXELS_PER_CELL;
/// The texture's format: a signed byte a texel, from −1 to 1, filtered by every GPU. Its steps, a 127th, vanish in
/// the filtering between texels.
const NOISE_FORMAT: TextureFormat = TextureFormat::R8Snorm;
/// The largest value of a texel of [`NOISE_FORMAT`].
const TEXEL_MAX: f32 = 127.0;
/// Blender's scale of Perlin's noise in 3D, from about ±1.02 to about ±1.
const PERLIN_SCALE: f32 = 0.982;
/// A hash's multiplier and increment (a linear congruential generator's, Numerical Recipes').
const HASH_MULTIPLIER: u32 = 1_664_525;
const HASH_INCREMENT: u32 = 1_013_904_223;
/// The bits a hash shifts down to mix its upper half into its lower one.
const HASH_SHIFT: u32 = 16;
/// The bits of a hash choosing one of 16 gradients: the 12 edges of a cube, 4 repeated (Perlin's improved noise).
const GRADIENT_BITS: u32 = 15;

/// A hash of the lattice point `corner` (Jarzynski and Olano's `pcg3d`, its first value).
fn hash(corner: UVec3) -> u32 {
    let mut value = corner
        .wrapping_mul(UVec3::splat(HASH_MULTIPLIER))
        .wrapping_add(UVec3::splat(HASH_INCREMENT));
    value.x = value.x.wrapping_add(value.y.wrapping_mul(value.z));
    value.y = value.y.wrapping_add(value.z.wrapping_mul(value.x));
    value.z = value.z.wrapping_add(value.x.wrapping_mul(value.y));
    value ^= value >> HASH_SHIFT;
    value.x = value.x.wrapping_add(value.y.wrapping_mul(value.z));
    value.y = value.y.wrapping_add(value.z.wrapping_mul(value.x));
    value.z = value.z.wrapping_add(value.x.wrapping_mul(value.y));
    value.x
}

/// The gradient of `hash`, one of the 12 edges of a cube, dotted with `offset` (Perlin's improved noise).
fn gradient(hash: u32, offset: Vec3) -> f32 {
    let choice = hash & GRADIENT_BITS;
    let first = if choice < 8 { offset.x } else { offset.y };
    let second = match choice {
        0..4 => offset.y,
        12 | 14 => offset.x,
        _ => offset.z,
    };
    let first = if choice & 1 == 0 { first } else { -first };
    let second = if choice & 2 == 0 { second } else { -second };
    first + second
}

/// Perlin's quintic fade: the noise's slope continuous across cells.
fn fade(within: f32) -> f32 {
    within * within * within * (within * (within * 6.0 - 15.0) + 10.0)
}

/// Perlin's gradient noise at `point`, in cells of the lattice, its lattice repeating every [`NOISE_CELLS`]: from
/// about −1 to 1, smooth, 0 at each lattice point.
fn perlin(point: Vec3) -> f32 {
    let base = point.floor();
    let cell = base.as_ivec3();
    let within = point - base;
    let corner = |step: IVec3| {
        let wrapped = (cell + step).rem_euclid(IVec3::splat(NOISE_CELLS as i32));
        gradient(hash(wrapped.as_uvec3()), within - step.as_vec3())
    };
    let [x, y, z] = [within.x, within.y, within.z].map(fade);
    let lerp = |from: f32, to: f32, by: f32| from + (to - from) * by;
    let plane = |height: i32| {
        let row = |depth: i32| {
            lerp(
                corner(IVec3::new(0, depth, height)),
                corner(IVec3::new(1, depth, height)),
                x,
            )
        };
        lerp(row(0), row(1), y)
    };
    PERLIN_SCALE * lerp(plane(0), plane(1), z)
}

/// The texture's texels, x fastest, then y, then z: the noise at each texel's center.
fn texels() -> Vec<i8> {
    let side = NOISE_TEXELS as usize;
    let mut texels = Vec::with_capacity(side * side * side);
    let cell = |texel: u32| (texel as f32 + 0.5) / TEXELS_PER_CELL as f32;
    for z in 0..NOISE_TEXELS {
        for y in 0..NOISE_TEXELS {
            for x in 0..NOISE_TEXELS {
                let noise = perlin(Vec3::new(cell(x), cell(y), cell(z))).clamp(-1.0, 1.0);
                // Within −127 and 127: the cast loses nothing.
                #[allow(clippy::cast_possible_truncation)]
                texels.push((noise * TEXEL_MAX).round() as i8);
            }
        }
    }
    texels
}

/// The fog's noise on the GPU: its texture, and the sampler reading it, repeating it across space.
pub(crate) struct FogNoise {
    view: TextureView,
    sampler: Sampler,
}

impl FogNoise {
    /// The noise, made and copied to the GPU.
    pub(crate) fn new(device: &Device, queue: &Queue) -> Self {
        let texels = texels();
        let texture = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("render.fog_noise"),
                size: Extent3d {
                    width: NOISE_TEXELS,
                    height: NOISE_TEXELS,
                    depth_or_array_layers: NOISE_TEXELS,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D3,
                format: NOISE_FORMAT,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&texels),
        );
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("render.fog_noise"),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Nearest,
            ..SamplerDescriptor::default()
        });
        Self {
            view: texture.create_view(&TextureViewDescriptor::default()),
            sampler,
        }
    }

    /// How a shader including `shaders/fog_density.wgsl` declares the noise (`fog_noise`) at `first` and its sampler
    /// (`fog_noise_sampler`) at `first + 1`.
    pub(crate) fn layout_entries(
        first: u32,
        visibility: ShaderStages,
    ) -> [BindGroupLayoutEntry; 2] {
        [
            BindGroupLayoutEntry {
                binding: first,
                visibility,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: first + 1,
                visibility,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ]
    }

    /// The noise and its sampler, bound at `first` and `first + 1` of a group laid out with
    /// [`layout_entries`](Self::layout_entries).
    pub(crate) fn entries(&self, first: u32) -> [BindGroupEntry<'_>; 2] {
        [
            BindGroupEntry {
                binding: first,
                resource: BindingResource::TextureView(&self.view),
            },
            BindGroupEntry {
                binding: first + 1,
                resource: BindingResource::Sampler(&self.sampler),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_tiles_the_noise_as_the_texture_holds_it() {
        let shader = include_str!("shaders/fog_density.wgsl");
        let constant = format!("const NOISE_CELLS: f32 = {NOISE_CELLS}.0;");
        assert!(shader.contains(&constant), "`{constant}` missing");
    }

    #[test]
    fn the_noise_is_zero_at_the_lattice_s_points_and_within_one_elsewhere() {
        for point in [Vec3::ZERO, Vec3::new(3.0, -2.0, 7.0), Vec3::splat(5.0)] {
            assert!(perlin(point).abs() < 1e-6, "{point}");
        }
        let texels = texels();
        assert_eq!(texels.len(), (NOISE_TEXELS as usize).pow(3));
        let mean = texels.iter().map(|&texel| f32::from(texel)).sum::<f32>() / texels.len() as f32;
        assert!(mean.abs() < TEXEL_MAX * 0.05, "a mean of {mean}");
        assert!(texels.iter().any(|&texel| texel > 80) && texels.iter().any(|&texel| texel < -80));
    }

    #[test]
    fn the_noise_tiles_space_without_a_seam() {
        let cells = NOISE_CELLS as f32;
        for along in [0.1_f32, 0.37, 0.5, 0.93] {
            let point = Vec3::new(along, along * 2.3, along * 4.1);
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let moved = perlin(point + axis * cells);
                assert!((perlin(point) - moved).abs() < 1e-5, "{point} along {axis}");
            }
        }
        // Continuous across the tile's edge: as much change over a step there as anywhere.
        let step = 1e-3;
        let edge = Vec3::new(cells, 0.4, 0.7);
        let across = (perlin(edge + Vec3::X * step) - perlin(edge - Vec3::X * step)).abs();
        assert!(across < 0.01, "{across}");
    }

    #[test]
    fn the_noise_is_smooth_across_its_cells() {
        // Its slope continuous: the change over two small steps either side of a cell's face is nearly the same.
        let step = 1e-3;
        let face = Vec3::new(3.0, 1.3, 2.6);
        let before = perlin(face) - perlin(face - Vec3::X * step);
        let after = perlin(face + Vec3::X * step) - perlin(face);
        assert!((before - after).abs() < 1e-4, "{before} then {after}");
    }
}
