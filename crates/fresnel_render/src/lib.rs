//! Rendering layer of the Fresnel engine, on top of wgpu (ADR 0002): the rest of the engine and the games never
//! see wgpu.
//!
//! A [`Renderer`] chooses the GPU (a discrete one first, Vulkan before DX12: ADR 0024), opens it, and draws each
//! frame into the window's surface: the [`Sprite`]s of the world fill a G-buffer (ADR 0042), which the world's
//! lights light (ADR 0043), with the [`ClearColor`] resource where nothing was drawn, bloomed as the [`Bloom`]
//! resource says (ADR 0046), under the exposure and with the grading of the place the camera looks at (the
//! [`PostProcess`] of the volumes there, blended into the [`FramePostProcess`] resource: ADR 0080), shown through
//! the [`Tonemapping`] resource (ADR 0045),
//! smoothed by the anti-aliasing (by default the temporal anti-aliasing, which also steadies the detail inside
//! sprites, ADR 0050; or SMAA or FXAA on its edges, ADR 0047); then it draws the [`DebugLines`] resource over it,
//! through the [`Camera`] resource, then the [`ScreenText`] resource, in the window's pixels (ADR 0064). What each effect may cost is the player's choice, the [`RenderQuality`]
//! resource: a [`QualityPreset`] (Low, Medium, High, Ultra), each effect adjustable on its own (ADR 0051). It follows the window's size, presents with VSync on or off, and recovers on
//! its own when the surface goes out of date or is lost; a lost GPU is reported as [`Error::DeviceLost`].
//!
//! The windowed runner of `fresnel_platform` owns the renderer: it creates it with the window, adds the
//! renderer's presentation systems ([`add_render_systems`]) and calls it after the presentation of each visible
//! frame. Games describe what to draw through components and resources: an entity with a
//! [`Position`](fresnel_app::Position) and a [`Sprite`] cut from a [`Texture`] is drawn, facing the
//! camera, opaque where its image covers more than half a pixel, moving smoothly between two ticks; a depth
//! buffer keeps the nearest sprite at each pixel. Sprites sharing a texture are drawn together, in one draw
//! call. Textures are assets, loaded from PNG files in the
//! background into the [`Assets<Texture>`](fresnel_assets::Assets) resource: a sprite is drawn once its texture
//! is ready, and shows a magenta and black checkerboard if it failed to load.
//!
//! An entity with a `Position` and an [`AnimatedSprite`] is drawn the same way, from a sprite packed into atlases
//! by `fresnel_tools pack` ([`PackedSprite`](fresnel_assets::PackedSprite), loaded into the
//! [`Assets<PackedSprite>`](fresnel_assets::Assets) resource): the frame of its animation at its time, seen from
//! the direction nearest the one it faces, its anchor on the entity's position, at the project's pixels per
//! meter, with every layer of its page: normals, a depth for each pixel, its material and its emission. Sprites
//! sharing a page are drawn together. Pages have mipmaps, read at the level the sprite's size on screen asks for,
//! biased by the [`MipmapBias`] resource (ADR 0048), so that their fine detail stays steady as the camera moves.
//!
//! An entity with a `Position` and a [`Decal`] lays a mark on the world (ADR 0081): an image rendered from above
//! (a packed sprite of a decal), projected through a box onto the packed sprites taking decals (static models, by
//! default), whose look it changes after they are drawn, lit like them. Decals with a lifetime fade out and are
//! removed by the simulation, the oldest first beyond the [`DecalLimit`] resource.
//!
//! Lights are components too, in physical units: a [`PointLight`] at an entity's `Position` (lumens), a
//! [`SpotLight`] shining from it into a cone (lumens, Blender's cone), one [`DirectionalLight`] for the sun or the
//! moon (lux), an [`AmbientLight`] for the sky and the ground (lux): the scene's, and each place's own, carried by
//! a volume. Every
//! sprite is lit by them, physically based: its base color, normals, roughness and metallic decide how it
//! scatters and reflects the light, its ambient occlusion how much of the surroundings it sees. Without any
//! ambient light, a default one shows base colors as they are.
//!
//! Thousands of point and spot lights can light a frame: each pixel pays only for those reaching what its tile of
//! the screen shows (ADR 0044, ADR 0079). The quality's [`LightCulling`] bounds how many the frame and each tile take; beyond, the
//! brightest are kept, with a warning.
//!
//! The [`Camera`] is orthographic, at the project's [`CameraAngle`]. Its [`CameraView`] converts between the
//! window's pixels and the world, for instance to find the point of the ground under the cursor:
//!
//! ```
//! use fresnel_core::math::{UVec2, Vec2};
//! use fresnel_render::{Camera, CameraAngle};
//!
//! let camera = Camera {
//!     angle: CameraAngle::ISOMETRIC,
//!     ..Camera::default()
//! };
//! let view = camera.view(UVec2::new(1920, 1080));
//! let aimed = view.ground_point(Vec2::new(1200.0, 400.0));
//! assert!(aimed.is_some());
//! ```
//!
//! # Features
//!
//! - `dev`: hot reload of textures and packed sprites, through `fresnel_assets`' own; the debug view, showing
//!   the light alone, the lights per tile, each layer of the G-buffer, the bloom or the motion in turn instead of
//!   the picture (`Renderer::show_next_debug_view`).
//! - `profiling`: records zones for acquiring the frame's image (`render.acquire`, which includes waiting for
//!   the display with VSync on), sorting the sprites and putting them in order (`render.sprites.sort`,
//!   `render.sprites.fill`), recording and submitting the GPU work (`render.submit`) and presenting
//!   (`render.present`), counts frames skipped for want of an image (`render.skipped_frames`) and sets the
//!   sprites (`render.sprites`), decals (`render.decals`), draw calls (`render.draw_calls`) and debug line segments
//!   (`render.debug_lines`) drawn, the point lights lighting the frame (`render.lights`), the tiles touched by
//!   more lights than they list (`render.light_tiles_full`) and the most lights touching a tile
//!   (`render.lights_per_tile_max`), through `fresnel_core`'s profiling. Times each render and compute pass on the GPU
//!   (GPU zones, measured a few frames late) and sets the GPU time of the frame (`render.gpu_frame_ns`), when
//!   the GPU supports timestamp queries. Draws the profiling overlay over the frame while it shows
//!   (`Renderer::toggle_profiling_overlay`, fed by `Renderer::record_frame_profile`): the frame's times and
//!   their graph, the quality in use, the costliest zones, the GPU passes and the counters, in an embedded
//!   bitmap font. Enables
//!   `fresnel_assets`' profiling: the textures' loading zones and counters.
//!
//! Design notes: `docs/architecture/rendering.md`.

#![forbid(unsafe_code)]

mod adapter;
mod ambient_light;
mod animated_sprite;
mod anti_aliasing;
mod anti_aliasing_pass;
mod asset_mirror;
mod block_on;
mod bloom;
mod bloom_pass;
mod camera;
mod clear_color;
mod color;
mod debug_lines;
mod decal;
mod decal_list;
mod decal_pass;
mod depth_pyramid;
mod drawn_sprite;
mod error;
mod exposure;
mod film_grain;
mod fog;
mod fog_noise;
mod frame_buffer;
#[cfg(feature = "dev")]
mod frame_capture;
mod fxaa_pass;
mod gbuffer;
mod gpu;
mod gpu_ambient;
mod gpu_fog;
mod gpu_pages;
mod gpu_textures;
mod gpu_volumes;
mod grid_pass;
// The same interface with and without the `profiling` feature, so that the renderer needs no `cfg`.
mod gpu_lights;
#[cfg(feature = "profiling")]
mod gpu_timer;
#[cfg(not(feature = "profiling"))]
#[path = "gpu_timer_disabled.rs"]
mod gpu_timer;
mod hud;
mod light;
mod light_culling;
mod light_culling_pass;
mod light_list;
mod lighting_pass;
mod line_pass;
mod lookup_texture;
mod mask_overlay;
mod mesh_casters;
mod mipmap_bias;
mod output_pass;
mod picking;
mod pipeline;
mod placed_volume;
mod post_process;
mod present;
mod presentation;
mod readback;
mod reflection_pass;
mod reflections;
// The same interface with and without the `profiling` feature, so that the renderer needs no `cfg`.
#[cfg(feature = "profiling")]
mod profiling_overlay;
#[cfg(not(feature = "profiling"))]
#[path = "profiling_overlay_disabled.rs"]
mod profiling_overlay;
mod quality;
mod render_target;
mod renderer;
mod scene;
mod screen_pass;
mod screen_text;
mod scripting;
mod shadow_maps;
mod shadow_markers;
mod shadow_pass;
mod shadow_slots;
mod shadows;
mod shows_through;
mod shows_through_pass;
mod smaa_pass;
mod sprite;
mod sprite_layer;
mod sprite_list;
mod sprite_pass;
mod sprite_sheet;
mod surface;
mod taa_pass;
#[cfg(test)]
mod test_support;
mod texture;
mod tonemapping;
mod ui;
mod ui_pass;
mod uniform;
mod view_uniform;
#[cfg(feature = "dev")]
mod volume_lines;
mod volumetric_fog;
mod volumetric_fog_pass;

pub use ambient_light::{AmbientLight, BlendedAmbientLight};
pub use animated_sprite::AnimatedSprite;
pub use anti_aliasing::AntiAliasing;
pub use bloom::{Bloom, BloomResolution};
pub use camera::{Camera, CameraAngle, CameraView};
pub use clear_color::ClearColor;
pub use color::Color;
pub use debug_lines::DebugLines;
pub use decal::{Decal, DecalBox, DecalImage, DecalLayers, DecalLimit, decal_image};
pub use error::Error;
pub use exposure::Exposure;
pub use fog::{BlendedFog, Fog};
pub use grid_pass::SceneGrid;
pub use light::{AreaLight, DirectionalLight, PointLight, SpotLight};
pub use light_culling::LightCulling;
pub use mipmap_bias::MipmapBias;
pub use output_pass::DebugView;
pub use picking::{PickArea, SceneSelection};
pub use post_process::{FramePostProcess, PostProcess};
pub use presentation::add_render_systems;
pub use quality::{QualityPreset, RenderQuality};
pub use reflections::{ReflectionQuality, ReflectionResolution, Reflections};
pub use renderer::Renderer;
pub use screen_text::{ScreenText, TextPlacement};
pub use shadows::{MAX_SHADOWED_LIGHTS, ShadowQuality, ShadowResolution, Shadows};
pub use shows_through::ShowsThrough;
pub use sprite::{Sprite, TextureRegion};
pub use texture::Texture;
pub use tonemapping::Tonemapping;
pub use ui::{ScenePanel, UiFilter, UiFrame, UiImage, UiRect, UiTexture, UiVertex};
pub use volumetric_fog::VolumetricFogQuality;
