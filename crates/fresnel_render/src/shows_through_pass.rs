//! The silhouettes of what shows through what hides it ([`ShowsThrough`](crate::ShowsThrough), ADR 0076). After the
//! G-buffer, the mask (`render.silhouettes.mask`) draws the sprites of the entities showing through again, marking
//! each pixel they cover with their color, hidden or shown, against the G-buffer's depth; once the frame's image is
//! made, the silhouettes (`render.silhouettes`) are blended over it from the mask, around the sprites showing
//! through only. Nothing runs in a frame where no sprite shows through.

use fresnel_core::math::{UVec2, Vec2};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType, BufferUsages,
    CommandEncoder, Device, Queue, ShaderStages, TextureFormat, TextureSampleType, TextureUsages,
    TextureView, TextureViewDimension,
};

use crate::camera::CameraView;
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gbuffer::GBuffer;
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::mask_overlay::{MaskOverlay, OverlayArea, OverlayShape};
use crate::shows_through::NOT_SHOWN_THROUGH;
use crate::sprite_layer::{LayerShape, SpriteLayer};
use crate::sprite_list::{SpriteInstance, SpriteList};
use crate::sprite_pass::FrameSprites;
use crate::view_uniform::{ViewUniform, with_view};

/// The sprites' shader, with the mask's vertex and fragment shaders.
const MASK_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/thickness.wgsl",
    "shaders/sprites.wgsl",
    "shaders/shows_through_mask.wgsl"
);

/// The mask: at each pixel a sprite showing through covers, its color, and whether it is hidden there.
const MASK: LayerShape = LayerShape {
    label: "render.silhouettes.mask",
    shader: MASK_SHADER,
    vertex: "vertex_mask",
    fragments: ("fragment_mask_plain", "fragment_mask_packed"),
    format: TextureFormat::Rgba8Unorm,
    depth: None,
    usage: TextureUsages::empty(),
};

/// The silhouettes, blended over the frame's image from the mask.
const SILHOUETTES: OverlayShape = OverlayShape {
    label: "render.silhouettes",
    shader: concat!(
        include_str!("shaders/screen_triangle.wgsl"),
        include_str!("shaders/shows_through.wgsl")
    ),
    mask: TextureSampleType::Float { filterable: false },
};

/// The color each sprite shows through in: as many as sprites, starting at a thousand.
const COLORS: BufferContents = BufferContents {
    label: "render.silhouettes.colors",
    items: "sprite colors shown through",
    initial_capacity: 1024,
    group_len: 1,
    usage: BufferUsages::STORAGE,
};

/// How far the silhouettes' outline reaches out of what it outlines, in pixels: `OUTLINE_RADIUS_PX` in
/// `shaders/shows_through.wgsl`.
const OUTLINE_RADIUS_PX: u32 = 2;
/// The corners of a sprite's quad, in fractions of its size from its bottom-left corner.
const QUAD_CORNERS: [Vec2; 4] = [
    Vec2::new(0.0, 0.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(0.0, 1.0),
    Vec2::new(1.0, 1.0),
];

/// Name of the mask's own group in graphics debuggers.
const GROUP_LABEL: &str = "render.silhouettes.group";
/// Where the mask's shader reads the sprites' colors, in its own group.
const COLORS_BINDING: u32 = 0;
/// Where the mask's shader reads the G-buffer's depth, in its own group.
const DEPTH_BINDING: u32 = 1;

/// The mask, the silhouettes, and what the mask reads.
pub(crate) struct ShowsThroughPass {
    colors: FrameBuffer<u32>,
    layout: BindGroupLayout,
    /// The mask's own group, and the colors and the depth it binds: made again when either is.
    bound: Option<(BindGroup, Buffer, TextureView)>,
    mask: SpriteLayer,
    silhouettes: MaskOverlay,
    /// The area of the frame the silhouettes may draw into; `None` when no sprite of the frame shows through, or
    /// none shows on the screen.
    area: Option<OverlayArea>,
}

impl ShowsThroughPass {
    /// The pass, the mask reading the camera from `view` and the sprites' textures as `textures` and `pages` bind
    /// them, the silhouettes drawn into images of `format`.
    pub(crate) fn new(
        device: &Device,
        reads: (&ViewUniform, &GpuTextures, &GpuPages),
        format: TextureFormat,
    ) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(GROUP_LABEL),
            entries: &[
                BindGroupLayoutEntry {
                    binding: COLORS_BINDING,
                    visibility: ShaderStages::VERTEX,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: DEPTH_BINDING,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        Self {
            colors: FrameBuffer::new(device, COLORS),
            mask: SpriteLayer::new(device, reads, &layout, MASK),
            silhouettes: MaskOverlay::new(device, SILHOUETTES, format),
            layout,
            bound: None,
            area: None,
        }
    }

    /// Copies to the GPU the colors the frame's `sprites`, seen through `camera`, show through in, if any shows
    /// through on the screen, and follows the size of `gbuffer`, whose depth the mask reads.
    pub(crate) fn prepare(
        &mut self,
        (device, queue): (&Device, &Queue),
        (sprites, camera): (&SpriteList, &CameraView),
        gbuffer: &GBuffer,
    ) {
        let Some(colors) = sprites.shown_through() else {
            self.area = None;
            return;
        };
        self.area = silhouettes_area(sprites.instances(), colors, camera, gbuffer.size());
        if self.area.is_none() {
            return;
        }
        self.colors.write(device, queue, colors);
        self.mask.prepare(device, gbuffer.size());
        let (buffer, depth) = (self.colors.buffer(), gbuffer.depth());
        let is_stale = self
            .bound
            .as_ref()
            .is_none_or(|(_, bound_buffer, bound_depth)| {
                bound_buffer != buffer || bound_depth != depth
            });
        if is_stale {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(GROUP_LABEL),
                layout: &self.layout,
                entries: &[
                    BindGroupEntry {
                        binding: COLORS_BINDING,
                        resource: buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: DEPTH_BINDING,
                        resource: BindingResource::TextureView(depth),
                    },
                ],
            });
            self.bound = Some((group, buffer.clone(), depth.clone()));
        }
    }

    /// Records the pass drawing the mask from `sprites`, seen through `view`, if a sprite shows through; returns its
    /// draw calls. After the G-buffer is filled.
    pub(crate) fn record_mask(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        sprites: (&FrameSprites<'_>, &ViewUniform),
    ) -> u32 {
        match &self.bound {
            Some((group, _, _)) if self.area.is_some() => {
                self.mask.record(encoder, timer, sprites, group)
            }
            _ => 0,
        }
    }

    /// Records the pass blending the silhouettes over `image`, the frame's image, if a sprite shows through;
    /// returns its draw calls.
    pub(crate) fn record_silhouettes(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (device, image): (&Device, &TextureView),
    ) -> u32 {
        let Some(area) = self.area else {
            return 0;
        };
        self.silhouettes.record(
            encoder,
            timer,
            device,
            (self.mask.image(), image, Some(area)),
        )
    }
}

/// The area of a screen of `size` pixels, seen through `camera`, that the silhouettes of `instances` may draw into,
/// each showing through in its color of `colors`: around the quads of those showing through, grown by the outline,
/// within the screen; `None` if none shows on it.
fn silhouettes_area(
    instances: &[SpriteInstance],
    colors: &[u32],
    camera: &CameraView,
    size: UVec2,
) -> Option<OverlayArea> {
    let axes = camera.axes();
    let corners = instances
        .iter()
        .zip(colors)
        .filter(|&(_, &color)| color != NOT_SHOWN_THROUGH)
        .flat_map(|(sprite, _)| {
            QUAD_CORNERS.map(|corner| {
                let offset = (corner - sprite.anchor) * sprite.size;
                camera.world_to_screen(sprite.position + axes.right * offset.x + axes.up * offset.y)
            })
        });
    let (low, high) = corners.fold(
        (Vec2::INFINITY, Vec2::NEG_INFINITY),
        |(low, high), corner| (low.min(corner), high.max(corner)),
    );
    // The pixels the quads touch, then the outline around them.
    let reach = OUTLINE_RADIUS_PX as f32;
    let min = (low.floor() - reach).max(Vec2::ZERO);
    let max = (high.ceil() + reach).min(size.as_vec2());
    // Lossless: within the screen, whole pixels.
    min.cmplt(max).all().then(|| OverlayArea {
        min: min.as_uvec2(),
        max: max.as_uvec2(),
    })
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::Vec3;

    use super::*;
    use crate::camera::{Camera, CameraAngle};
    use crate::shows_through::ShowsThrough;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn the_shaders_compile() {
        assert_shader_is_valid(MASK_SHADER);
        assert_shader_is_valid(SILHOUETTES.shader);
        assert!(SILHOUETTES.shader.contains(&format!(
            "const OUTLINE_RADIUS_PX: i32 = {OUTLINE_RADIUS_PX};"
        )));
    }

    #[test]
    fn silhouettes_draw_around_the_sprites_showing_through_within_the_screen() {
        let size = UVec2::new(1920, 1080);
        // Top-down: +X right, +Y up the screen, 10 m across the height, 108 pixels a meter.
        let camera = Camera {
            target: Vec3::ZERO,
            angle: CameraAngle::TOP_DOWN,
            view_height: 10.0,
        }
        .view(size);
        let sprite = |x: f32| SpriteInstance {
            position: Vec3::new(x, 0.0, 0.0),
            size: Vec2::splat(1.0),
            anchor: Vec2::splat(0.5),
            ..SpriteInstance::default()
        };
        let shown = ShowsThrough::default().gpu_color();
        let colors = [shown, NOT_SHOWN_THROUGH];
        let area = silhouettes_area(&[sprite(0.0), sprite(4.0)], &colors, &camera, size);
        // A meter across the middle, 108 pixels, and the outline.
        assert_eq!(
            area,
            Some(OverlayArea {
                min: UVec2::new(906 - 2, 486 - 2),
                max: UVec2::new(1014 + 2, 594 + 2),
            })
        );
        let off_screen = silhouettes_area(&[sprite(-20.0)], &[shown], &camera, size);
        assert_eq!(off_screen, None);
    }
}
