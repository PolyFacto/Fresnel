//! The passes that draw the sprites through the camera into the HDR target: the opaque pass,
//! with a depth buffer, into the buffers of the lighting, the lighting pass, the reflections,
//! then the transparency pass, which draws the particles among the sprites.

use std::collections::HashSet;
use std::marker::PhantomData;

use bytemuck::Pod;
use fresnel_assets::{Assets, Handle, Image};
use fresnel_ecs::{Entity, World};
use fresnel_math::WorldPos;
use fresnel_math::glam::Mat3;
use fresnel_spatial::SpatialIndex;

use crate::batch::{
    Batch, NO_DEPTH_MAP, NO_NORMAL_MAP_FLAT, NO_NORMAL_MAP_UPRIGHT, NO_ORM_MAP, SpriteBatches,
    SpriteInstance, SpriteTextures, TransparentBatch, no_normal_map,
};
use crate::depth_map::DEPTH_MAP_ZERO;
use crate::hdr::{HDR_FORMAT, before_toe};
use crate::lighting::{
    AmbientUniform, DEPTH_BINDING, LIGHTING_BUFFER_FORMATS, LightingPass, ambient_layout_entry,
    depth_layout_entry,
};
use crate::lights::{FrameLights, LightBuffers, LightSpace};
use crate::material::{DEFAULT_ORM, default_normal, normal_map_texel};
use crate::particle_batch::{GroupShape, MAX_PARTICLES, ParticleBatches, ParticleInstance};
use crate::reflections::{ReflectionInputs, ReflectionPass};
use crate::textures::{
    DepthMapKind, GpuTexture, ImageKind, NormalMapKind, OrmMapKind, TextureKind, Textures,
};
use crate::view::{View, ViewUniform};
use crate::visible::{ScreenRect, reach};
use crate::{AmbientLight, Blend, Camera, Orientation, Particles, Region, RenderConfig, Sprite};

/// The vertices of the quad of a sprite or of a particle, in a triangle strip.
const QUAD_VERTICES: u32 = 4;
/// The number of instances an instance buffer holds at first. It grows to the next power of two
/// when a frame draws more.
pub(crate) const INITIAL_INSTANCES: usize = 1024;

/// The source of the shader of the sprites, after the mapping of the depths into the depth
/// buffer, which it shares with the particles, and the rays through the depth buffer, the PBR
/// model and the dynamic lights, which it shares with the lighting pass.
pub(crate) const SPRITE_SHADER: &str = concat!(
    include_str!("depth.wgsl"),
    include_str!("ray.wgsl"),
    include_str!("pbr.wgsl"),
    include_str!("lights.wgsl"),
    include_str!("sprite.wgsl"),
);

/// The bind groups of the pipelines of the sprites: the view and the ambient light, the image,
/// the depth map, the normal map and the ORM map. One more than the 4 the default limits of wgpu
/// give: the renderer asks for them (see `renderer::device_limits`).
pub(crate) const SPRITE_BIND_GROUPS: u32 = 5;
/// The source of the shader of the particles, after the mapping of the depths into the depth
/// buffer, which it shares with the sprites.
pub(crate) const PARTICLE_SHADER: &str =
    concat!(include_str!("depth.wgsl"), include_str!("particle.wgsl"));

/// How a sprite is read from its instance buffer: `SpriteInstance` in `batch.rs`.
const SPRITE_ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x2,
    3 => Float32x4
];
/// How a particle is read from its instance buffer: `ParticleInstance` in `particle_batch.rs`.
const PARTICLE_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32x2,
    3 => Float32x4,
    4 => Float32x4
];

/// The format of the depth buffer.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The depth of the pixels no sprite covers: the back of the depth buffer, behind every sprite.
const DEPTH_BACK: f32 = 0.0;
/// What the buffers of the lighting hold where no opaque pixel is: an albedo of alpha `0.0`,
/// which the lighting pass leaves to the background.
const NO_OPAQUE_PIXEL: wgpu::Color = wgpu::Color::TRANSPARENT;

/// sRGB values up to this one are on the linear segment of the sRGB curve.
const SRGB_LINEAR_LIMIT: f64 = 0.040_45;
/// The slope of the linear segment of the sRGB curve.
const SRGB_LINEAR_SLOPE: f64 = 12.92;
/// The offset of the power segment of the sRGB curve.
const SRGB_OFFSET: f64 = 0.055;
/// The exponent of the power segment of the sRGB curve.
const SRGB_GAMMA: f64 = 2.4;

/// Draws the sprites of a world through its camera, lit by its [`AmbientLight`] and its
/// [`Light`](crate::Light)s, and its particles among them.
///
/// The opaque pass draws the opaque pixels of the sprites, which the depth buffer puts in front
/// of each other, whatever the order they are drawn in, into the buffers of the lighting, which
/// the lighting pass then lights into the HDR target. The smooth opaque pixels reflect what is
/// around them on the screen (see `reflections.rs`). The transparency pass then draws the
/// semi-transparent pixels, lit by the same model, and the groups of particles of the
/// [`Particles`] of the world, sorted back to front and blended over what is behind them, and
/// hidden by the opaque pixels in front of them.
pub(crate) struct SpritePass {
    config: RenderConfig,
    opaque_pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,
    /// The pipeline of the particles of [`Blend::Alpha`].
    alpha_particle_pipeline: wgpu::RenderPipeline,
    /// The pipeline of the particles of [`Blend::Additive`].
    additive_particle_pipeline: wgpu::RenderPipeline,
    depth: DepthBuffer,
    /// A depth buffer of one texel, bound to the opaque pass in place of the depth buffer, which
    /// it writes, and cannot read at the same time: it lights nothing.
    stand_in_depth: DepthBuffer,
    lighting: LightingPass,
    reflections: ReflectionPass,
    /// The lights of the frame, gathered from the world.
    lights: FrameLights,
    /// The buffers the shaders read the lights of the frame from.
    light_buffers: LightBuffers,
    view: ViewUniform,
    /// The layout of the bind group of the view, the ambient light, the depth buffer and the
    /// lights, for the sprites.
    sprite_frame_layout: wgpu::BindGroupLayout,
    /// The bind group of the view, the ambient light, the stand-in depth buffer and the lights,
    /// for the opaque pass.
    opaque_frame: wgpu::BindGroup,
    /// The bind group of the view, the ambient light, the depth buffer and the lights, for the
    /// transparency pass, whose pixels the opaque ones shadow.
    transparent_frame: wgpu::BindGroup,
    /// Whether the world of the last [`prepare`](Self::prepare) had a camera, so that the view
    /// was written.
    has_camera: bool,
    sprite_instances: InstanceBuffer<SpriteInstance>,
    particle_instances: InstanceBuffer<ParticleInstance>,
    images: Textures<ImageKind>,
    depth_maps: Textures<DepthMapKind>,
    normal_maps: Textures<NormalMapKind>,
    orm_maps: Textures<OrmMapKind>,
    /// A depth map of one pixel that adds nothing, bound to the sprites without a depth map.
    no_depth_map: GpuTexture,
    /// A normal map of one pixel facing up the world, bound to the flat sprites without a normal
    /// map.
    no_normal_map_flat: GpuTexture,
    /// A normal map of one pixel facing the camera, bound to the upright sprites without a normal
    /// map.
    no_normal_map_upright: GpuTexture,
    /// An ORM map of one pixel of the default values, bound to the sprites without an ORM map.
    no_orm_map: GpuTexture,
    batches: SpriteBatches,
    particles: ParticleBatches,
    /// Whether a world with several cameras was already reported, so that it is logged once.
    warned_cameras: bool,
    /// The images whose sprites or groups of particles drew a region out of them, by the index
    /// of their handle, so that each one is logged once.
    warned_regions: HashSet<u32>,
    /// Whether a frame with more than [`MAX_PARTICLES`] particles in view was already reported,
    /// so that it is logged once.
    warned_max_particles: bool,
    /// The maps whose sprites drew an image of another size, by the label of their kind and the
    /// index of their handle, so that each one is logged once.
    warned_maps: HashSet<(&'static str, u32)>,
    /// The images whose sprites reached further than the reach of the configuration, by the
    /// index of their handle, so that each one is logged once.
    warned_reaches: HashSet<u32>,
}

/// What the sprites of one frame are prepared with.
struct Frame<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    assets: &'a Assets,
    /// The world position of the camera.
    camera: WorldPos,
    /// The rectangle of the screen the target shows.
    shown: ScreenRect,
}

impl SpritePass {
    /// The pass of the sprites of a game set up by `config`, drawing into HDR targets.
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, config: RenderConfig) -> Self {
        let (width, height) = config.reference_size;
        assert!(
            width > 0 && height > 0,
            "the reference resolution must not be empty, got {width}×{height}"
        );
        let images = Textures::new(device);
        let depth_maps = Textures::new(device);
        let normal_maps = Textures::new(device);
        let orm_maps = Textures::new(device);
        let one_texel = (1, 1);
        let no_depth_map =
            depth_maps.create(device, queue, one_texel, &DEPTH_MAP_ZERO.to_le_bytes());
        let [no_normal_map_flat, no_normal_map_upright] = [Orientation::Flat, Orientation::Upright]
            .map(|orientation| {
                let normal = default_normal(&config.projection, orientation);
                normal_maps.create(device, queue, one_texel, &normal_map_texel(normal))
            });
        let no_orm_map = orm_maps.create(device, queue, one_texel, &DEFAULT_ORM);
        let depth = DepthBuffer::new(device, one_texel);
        let stand_in_depth = DepthBuffer::new(device, one_texel);
        let light_buffers = LightBuffers::new(device);
        let background = background(config.clear_color);
        let lighting = LightingPass::new(device, background, &depth.view, &light_buffers);
        let view = ViewUniform::new(device);
        let sprite_frame_layout = sprite_frame_layout(device);
        let [opaque_frame, transparent_frame] = sprite_frames(
            device,
            &sprite_frame_layout,
            &view,
            &lighting,
            [&stand_in_depth, &depth],
            &light_buffers,
        );
        let sprite_layouts = [
            &sprite_frame_layout,
            images.layout(),
            depth_maps.layout(),
            normal_maps.layout(),
            orm_maps.layout(),
        ];
        debug_assert_eq!(sprite_layouts.len(), SPRITE_BIND_GROUPS as usize);
        let sprites = Pipelines::new(
            device,
            "sprites",
            SPRITE_SHADER,
            &sprite_layouts,
            &SPRITE_ATTRIBUTES,
            size_of::<SpriteInstance>(),
        );
        let particles = Pipelines::new(
            device,
            "particles",
            PARTICLE_SHADER,
            &[view.layout(), images.layout()],
            &PARTICLE_ATTRIBUTES,
            size_of::<ParticleInstance>(),
        );
        Self {
            config,
            opaque_pipeline: sprites.create(device, &OPAQUE),
            transparent_pipeline: sprites.create(device, &TRANSPARENT),
            alpha_particle_pipeline: particles.create(device, &ALPHA_PARTICLES),
            additive_particle_pipeline: particles.create(device, &ADDITIVE_PARTICLES),
            depth,
            stand_in_depth,
            lighting,
            reflections: ReflectionPass::new(device),
            lights: FrameLights::default(),
            light_buffers,
            view,
            sprite_frame_layout,
            opaque_frame,
            transparent_frame,
            has_camera: false,
            sprite_instances: InstanceBuffer::new(device, "sprite instances"),
            particle_instances: InstanceBuffer::new(device, "particle instances"),
            images,
            depth_maps,
            normal_maps,
            orm_maps,
            no_depth_map,
            no_normal_map_flat,
            no_normal_map_upright,
            no_orm_map,
            batches: SpriteBatches::default(),
            particles: ParticleBatches::default(),
            warned_cameras: false,
            warned_regions: HashSet::new(),
            warned_max_particles: false,
            warned_maps: HashSet::new(),
            warned_reaches: HashSet::new(),
        }
    }

    /// Forgets the textures of the images and of the maps that the last update of `assets`
    /// reloaded, so that the next [`prepare`](Self::prepare) uploads their new version.
    ///
    /// Called every frame, drawn or not: the next update of the assets forgets the reloads.
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        self.images.forget_reloaded(assets);
        self.depth_maps.forget_reloaded(assets);
        self.normal_maps.forget_reloaded(assets);
        self.orm_maps.forget_reloaded(assets);
    }

    /// Reads the camera, the ambient light, the lights, the sprites in view and the particles of
    /// `world`, uploads the images and the maps not uploaded yet, and writes the buffers of the
    /// frame, for a target of `target_size` pixels.
    ///
    /// A world without an [`AmbientLight`] is lit by its default.
    ///
    /// When `world` holds a [`SpatialIndex`], the sprites, the point lights and the spots are
    /// those of the entities it finds near the screen; otherwise, every sprite and every light of
    /// `world` is looked at. Either way, only the sprites whose image covers part of the screen
    /// are drawn, and only the lights that reach part of it light the frame. When `world` holds
    /// [`Particles`], each of its particles whose image may cover part of the screen is drawn.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) {
        fresnel_profile::zone!("prepare sprites");
        let resized = self.depth.fit(device, target_size) | self.lighting.fit(device, target_size);
        let ambient = world
            .resource::<AmbientLight>()
            .copied()
            .unwrap_or_default();
        self.lighting.write(
            queue,
            &AmbientUniform::new(&ambient, &self.config.projection),
        );
        self.batches.clear();
        self.particles.clear();
        let camera = self.camera(world);
        self.has_camera = camera.is_some();
        let to_pixel = if let Some(camera) = camera {
            Some(self.prepare_view(device, queue, world, assets, target_size, camera))
        } else {
            self.lights.clear(target_size);
            None
        };
        // Without an ORM map, every opaque pixel is fully rough, and reflects nothing.
        let smooth = to_pixel.filter(|_| {
            self.batches
                .opaque()
                .iter()
                .any(|batch| batch.textures.orm_map != NO_ORM_MAP)
        });
        self.reflections.prepare(
            device,
            queue,
            smooth,
            target_size,
            &ReflectionInputs {
                ambient: self.lighting.ambient(),
                buffers: self.lighting.targets(),
                depth: &self.depth.view,
            },
            resized,
        );
        let grown = self.light_buffers.write(device, queue, &self.lights);
        if resized || grown {
            self.lighting
                .bind(device, &self.depth.view, &self.light_buffers);
            [self.opaque_frame, self.transparent_frame] = sprite_frames(
                device,
                &self.sprite_frame_layout,
                &self.view,
                &self.lighting,
                [&self.stand_in_depth, &self.depth],
                &self.light_buffers,
            );
        }
    }

    /// Prepares the frame seen from the camera at `camera`: the sprites in view, the lights that
    /// reach the screen and the particles, for a target of `target_size` pixels. Returns the
    /// matrix that turns a direction of the space of the camera into the pixels and the depth it
    /// moves by (see [`LightSpace::to_pixel`]).
    fn prepare_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
        camera: WorldPos,
    ) -> Mat3 {
        let projection = self.config.projection;
        let view = View::new(
            target_size,
            self.config.reference_size,
            projection.to_screen(camera),
        );
        let frame = Frame {
            device,
            queue,
            assets,
            camera,
            shown: ScreenRect::shown(&view, target_size),
        };
        let space = LightSpace::new(&projection, camera, &view, target_size);
        self.lights
            .gather(world, &space, &frame.shown, &self.config);
        if let Some(index) = world.resource::<SpatialIndex>() {
            let area = frame
                .shown
                .grown(self.config.sprite_reach)
                .ground_under(&projection);
            for entity in index.within(area) {
                // An entity despawned since the index was rebuilt has no sprite any more.
                if let Some(sprite) = world.get::<Sprite>(entity) {
                    self.add(&frame, entity, sprite);
                }
            }
        } else {
            for (entity, sprite) in world.query::<(Entity, &Sprite)>() {
                self.add(&frame, entity, sprite);
            }
        }
        if let Some(particles) = world.resource::<Particles>()
            && !particles.is_empty()
        {
            self.add_particles(&frame, particles);
        }
        self.batches.build(self.particles.runs());

        self.view.write(queue, &view);
        self.sprite_instances
            .write(device, queue, self.batches.instances());
        self.particle_instances
            .write(device, queue, self.particles.instances());
        space.to_pixel()
    }

    /// Lays out the particles of `particles` whose image is loaded and may cover part of the
    /// screen, from the back to the front.
    fn add_particles(&mut self, frame: &Frame<'_>, particles: &Particles) {
        fresnel_profile::zone!("prepare particles");
        let images = &mut self.images;
        let warned_regions = &mut self.warned_regions;
        self.particles.build(
            particles,
            &self.config.projection,
            frame.camera,
            &frame.shown,
            |group| {
                let image =
                    images.get_or_upload(frame.device, frame.queue, frame.assets, group.image)?;
                let Some(shape) = GroupShape::new(group.region, image.size) else {
                    report_region(
                        warned_regions,
                        frame.assets,
                        "a group of particles",
                        group.image,
                        group.region,
                    );
                    return None;
                };
                Some((group.image.index(), shape))
            },
        );
        if self.particles.overflowed() && !self.warned_max_particles {
            fresnel_log::warn!(
                "a frame draws more than {MAX_PARTICLES} particles in view: those in front of them \
                 are not drawn"
            );
            self.warned_max_particles = true;
        }
    }

    /// Adds `sprite`, of `entity`, to the frame if its image and its maps are loaded, and it
    /// covers part of the screen.
    fn add(&mut self, frame: &Frame<'_>, entity: Entity, sprite: &Sprite) {
        let Some(image) =
            self.images
                .get_or_upload(frame.device, frame.queue, frame.assets, sprite.image)
        else {
            return;
        };
        let image_size = image.size;
        let projection = &self.config.projection;
        let Some((depth, instance)) = sprite.layout(projection, frame.camera, image_size) else {
            report_region(
                &mut self.warned_regions,
                frame.assets,
                "a sprite",
                sprite.image,
                sprite.region,
            );
            return;
        };
        // Most of the sprites looked at are out of the screen: their maps are not looked at.
        if !frame.shown.overlaps(&instance) {
            return;
        }
        let image = (sprite.image, image_size);
        let warned = &mut self.warned_maps;
        let Some(depth_map) = map_index(
            &mut self.depth_maps,
            warned,
            frame,
            image,
            sprite.depth_map,
            NO_DEPTH_MAP,
        ) else {
            return;
        };
        let Some(normal_map) = map_index(
            &mut self.normal_maps,
            warned,
            frame,
            image,
            sprite.normal_map,
            no_normal_map(sprite.orientation),
        ) else {
            return;
        };
        let Some(orm_map) = map_index(
            &mut self.orm_maps,
            warned,
            frame,
            image,
            sprite.orm_map,
            NO_ORM_MAP,
        ) else {
            return;
        };
        let sprite_reach = reach(projection, sprite.placement.position(), &instance);
        if sprite_reach > self.config.sprite_reach {
            self.report_reach(frame.assets, sprite, sprite_reach);
        }
        let textures = SpriteTextures {
            image: sprite.image.index(),
            depth_map,
            normal_map,
            orm_map,
        };
        self.batches
            .push(depth, sprite.orientation, textures, entity, instance);
    }

    /// The instances of the sprites the last [`prepare`](Self::prepare) kept, in the order of
    /// the transparency pass, then in the order of the opaque pass.
    #[cfg(test)]
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        self.batches.instances()
    }

    /// The instances of the particles the last [`prepare`](Self::prepare) kept, from the back
    /// to the front.
    #[cfg(test)]
    pub(crate) fn particle_instances(&self) -> &[ParticleInstance] {
        self.particles.instances()
    }

    /// The layout of the bind group of the view, for the passes drawn over the sprites.
    pub(crate) fn view_layout(&self) -> &wgpu::BindGroupLayout {
        self.view.layout()
    }

    /// The view of the frame prepared by the last [`prepare`](Self::prepare), if its world had a
    /// camera: the passes drawn over the sprites read it too.
    pub(crate) fn view(&self) -> Option<&ViewUniform> {
        self.has_camera.then_some(&self.view)
    }

    /// Records the drawing of the sprites and the particles prepared by
    /// [`prepare`](Self::prepare) into `target`, an HDR target, over the background: the opaque
    /// pass, the lighting pass, then the transparency pass.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        fresnel_profile::zone!("encode sprites");
        self.encode_opaque(encoder);
        self.encode_lighting(encoder, target);
        self.encode_reflections(encoder, target);
        self.encode_transparent(encoder, target);
    }

    /// Records the opaque pass, which draws the opaque pixels into the buffers of the lighting
    /// and the depth buffer, both cleared first, even without a sprite.
    pub(crate) fn encode_opaque(&self, encoder: &mut wgpu::CommandEncoder) {
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(NO_OPAQUE_PIXEL),
            store: wgpu::StoreOp::Store,
        };
        let mut pass = begin_pass(
            encoder,
            OPAQUE.label,
            &self.lighting.targets().map(|view| (view, clear)),
            &self.depth.view,
            Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(DEPTH_BACK),
                store: wgpu::StoreOp::Store,
            }),
        );
        if !self.batches.opaque().is_empty() {
            use_pipeline(
                &mut pass,
                &self.opaque_pipeline,
                &self.opaque_frame,
                &self.sprite_instances,
            );
            for batch in self.batches.opaque() {
                self.draw_sprites(&mut pass, batch);
            }
        }
    }

    /// Records the lighting pass, which lights the opaque pixels into `target`, an HDR target,
    /// over the background, or into the lit image of the reflections if the frame has any.
    pub(crate) fn encode_lighting(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        self.lighting
            .encode(encoder, self.reflections.lit_image().unwrap_or(target));
    }

    /// Records the reflections of the smooth opaque pixels into `target`, the HDR target the
    /// lighting pass was given, if the frame has any.
    pub(crate) fn encode_reflections(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        self.reflections.encode(encoder, target);
    }

    /// The reflections, for the tests.
    #[cfg(test)]
    pub(crate) fn reflections(&self) -> &ReflectionPass {
        &self.reflections
    }

    /// Records the transparency pass, which draws the semi-transparent pixels and the particles
    /// into `target`, an HDR target, if there are any.
    pub(crate) fn encode_transparent(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        if self.batches.transparent().is_empty() {
            return;
        }
        let load = wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        };
        let mut pass = begin_pass(
            encoder,
            TRANSPARENT.label,
            &[(target, load)],
            &self.depth.view,
            // Read only: the pixels read it to find their shadows too.
            None,
        );
        // The pipeline is switched only between a batch of sprites and one of particles, or
        // between two blendings of particles.
        let mut in_use = None;
        for batch in self.batches.transparent() {
            match batch {
                TransparentBatch::Sprites(batch) => {
                    if in_use != Some(TransparentPipeline::Sprites) {
                        use_pipeline(
                            &mut pass,
                            &self.transparent_pipeline,
                            &self.transparent_frame,
                            &self.sprite_instances,
                        );
                        in_use = Some(TransparentPipeline::Sprites);
                    }
                    self.draw_sprites(&mut pass, batch);
                }
                TransparentBatch::Particles(batch) => {
                    let particles = TransparentPipeline::Particles(batch.blend);
                    if in_use != Some(particles) {
                        let pipeline = match batch.blend {
                            Blend::Alpha => &self.alpha_particle_pipeline,
                            Blend::Additive => &self.additive_particle_pipeline,
                        };
                        self.use_view(&mut pass, pipeline, &self.particle_instances);
                        in_use = Some(particles);
                    }
                    // Every batch was made from uploaded images, in `prepare`.
                    let Some(image) = self.images.get(batch.image) else {
                        continue;
                    };
                    pass.set_bind_group(1, &image.bind_group, &[]);
                    pass.draw(0..QUAD_VERTICES, batch.instances.clone());
                }
            }
        }
    }

    /// Sets `pipeline`, a pipeline of the particles, on `pass`, with the view and the instances
    /// of `instances`.
    fn use_view<T: Pod>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        instances: &InstanceBuffer<T>,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, self.view.bind_group(), &[]);
        pass.set_vertex_buffer(0, instances.buffer().slice(..));
    }

    /// Records the draw call of the sprites of `batch` into `pass`, whose pipeline draws sprites.
    fn draw_sprites(&self, pass: &mut wgpu::RenderPass<'_>, batch: &Batch) {
        let textures = batch.textures;
        // Every batch was made from uploaded textures, in `prepare`.
        let Some(image) = self.images.get(textures.image) else {
            return;
        };
        let depth_map = match textures.depth_map {
            NO_DEPTH_MAP => Some(&self.no_depth_map),
            index => self.depth_maps.get(index),
        };
        let normal_map = match textures.normal_map {
            NO_NORMAL_MAP_FLAT => Some(&self.no_normal_map_flat),
            NO_NORMAL_MAP_UPRIGHT => Some(&self.no_normal_map_upright),
            index => self.normal_maps.get(index),
        };
        let orm_map = match textures.orm_map {
            NO_ORM_MAP => Some(&self.no_orm_map),
            index => self.orm_maps.get(index),
        };
        let (Some(depth_map), Some(normal_map), Some(orm_map)) = (depth_map, normal_map, orm_map)
        else {
            return;
        };
        for (index, texture) in [image, depth_map, normal_map, orm_map]
            .into_iter()
            .enumerate()
        {
            let group = u32::try_from(index + 1).expect("a sprite has 4 textures");
            pass.set_bind_group(group, &texture.bind_group, &[]);
        }
        pass.draw(0..QUAD_VERTICES, batch.instances.clone());
    }

    /// Logs that a sprite of `sprite.image` reaches `sprite_reach` reference pixels from the
    /// ground under its position, further than the reach of the configuration, once per image.
    fn report_reach(&mut self, assets: &Assets, sprite: &Sprite, sprite_reach: f32) {
        if self.warned_reaches.insert(sprite.image.index()) {
            fresnel_log::warn!(
                "a sprite of {} reaches {sprite_reach} reference pixels from the ground under its \
                 position, further than the sprite reach of {}: it may vanish near the \
                 edges of the screen",
                assets.path(sprite.image).display(),
                self.config.sprite_reach,
            );
        }
    }

    /// The position of the camera of `world`, if it has one.
    fn camera(&mut self, world: &mut World) -> Option<WorldPos> {
        let mut cameras = world.query::<&Camera>();
        let camera = cameras.next()?.position;
        if cameras.next().is_some() && !self.warned_cameras {
            fresnel_log::warn!("the world holds several cameras: the renderer draws through one");
            self.warned_cameras = true;
        }
        Some(camera)
    }
}

/// A pipeline of the transparency pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransparentPipeline {
    /// The one of the semi-transparent pixels of the sprites.
    Sprites,
    /// The one of the particles of a blending.
    Particles(Blend),
}

/// Logs that `what`, such as a sprite, draws `region` of `image`, which does not fit in it, once
/// per image: `warned` holds the indices of the handles of the images already logged.
fn report_region(
    warned: &mut HashSet<u32>,
    assets: &Assets,
    what: &str,
    image: Handle<Image>,
    region: Option<Region>,
) {
    if warned.insert(image.index()) {
        fresnel_log::error!(
            "{what} of {} draws the region {region:?}, which is empty or out of the image: it is \
             not drawn",
            assets.path(image).display(),
        );
    }
}

/// The background of `clear_color`, in sRGB, as the lighting pass draws it into the HDR target:
/// in linear colours, before the toe of the tonemapping, which brings it back to `clear_color`.
fn background(clear_color: [u8; 3]) -> wgpu::Color {
    let [r, g, b] = before_toe(clear_color.map(srgb_to_linear));
    wgpu::Color { r, g, b, a: 1.0 }
}

/// Sets `pipeline`, a pipeline of the sprites, on `pass`, with `frame`, the bind group of the
/// view, the ambient light, the depth buffer and the lights of its pass, and the instances of
/// `instances`.
fn use_pipeline<T: Pod>(
    pass: &mut wgpu::RenderPass<'_>,
    pipeline: &wgpu::RenderPipeline,
    frame: &wgpu::BindGroup,
    instances: &InstanceBuffer<T>,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, frame, &[]);
    pass.set_vertex_buffer(0, instances.buffer().slice(..));
}

/// The layout of the bind group that gives the sprites the view, the ambient light, the depth
/// buffer and the lights.
fn sprite_frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let [frame, lights, tiles, indices] = LightBuffers::layout_entries();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sprite frame"),
        entries: &[
            ViewUniform::layout_entry(0),
            ambient_layout_entry(1),
            depth_layout_entry(),
            frame,
            lights,
            tiles,
            indices,
        ],
    })
}

/// The bind groups of `layout` that give the sprites the view, `view`, the ambient light of
/// `lighting`, each depth buffer of `depths` and the lights of `lights`: for the opaque pass, with
/// the stand-in depth buffer, and for the transparency pass, with the depth buffer.
fn sprite_frames(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &ViewUniform,
    lighting: &LightingPass,
    depths: [&DepthBuffer; 2],
    lights: &LightBuffers,
) -> [wgpu::BindGroup; 2] {
    depths.map(|depth| sprite_frame(device, layout, view, lighting, &depth.view, lights))
}

/// The bind group of `layout` that gives the sprites the view, `view`, the ambient light of
/// `lighting`, the depth buffer `depth` and the lights of `lights`.
fn sprite_frame(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &ViewUniform,
    lighting: &LightingPass,
    depth: &wgpu::TextureView,
    lights: &LightBuffers,
) -> wgpu::BindGroup {
    let [frame, light_list, tiles, indices] = lights.entries();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite frame"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: view.buffer().as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: lighting.ambient().as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: DEPTH_BINDING,
                resource: wgpu::BindingResource::TextureView(depth),
            },
            frame,
            light_list,
            tiles,
            indices,
        ],
    })
}

/// The index the batches give to `map`, the map of a sprite of `image`, of `image_size` pixels,
/// once it is uploaded to `maps`, or `none` for a sprite without a map.
///
/// Returns `None`, and the sprite is not drawn, while the map is loading, if it failed to load,
/// if it is too large for the GPU, or if it is not the size of the image, which is logged once
/// per map: `warned` holds the kinds and the indices of the handles of the maps already logged.
fn map_index<K: TextureKind>(
    maps: &mut Textures<K>,
    warned: &mut HashSet<(&'static str, u32)>,
    frame: &Frame<'_>,
    (image, image_size): (Handle<Image>, (u32, u32)),
    map: Option<Handle<K::Asset>>,
    none: u32,
) -> Option<u32> {
    let Some(handle) = map else {
        return Some(none);
    };
    let texture = maps.get_or_upload(frame.device, frame.queue, frame.assets, handle)?;
    if texture.size != image_size {
        let (width, height) = texture.size;
        if warned.insert((K::LABEL, handle.index())) {
            fresnel_log::error!(
                "a sprite of {} has the {} {}, of {width}×{height} pixels, which is not the size \
                 of the image: it is not drawn",
                frame.assets.path(image).display(),
                K::LABEL,
                frame.assets.path(handle).display(),
            );
        }
        return None;
    }
    Some(handle.index())
}

/// What differs between the pipelines of the sprites in each pass, and of the particles of each
/// blending.
struct PassSettings {
    /// The label of the pass and of its pipeline.
    label: &'static str,
    /// The entry point of the fragment shader, which keeps the pixels the pass draws.
    fragment: &'static str,
    /// The formats of the targets the pixels are drawn into.
    targets: &'static [wgpu::TextureFormat],
    /// How the pixels drawn are blended over the targets.
    blend: Option<wgpu::BlendState>,
    /// Whether the pixels drawn write their depth.
    depth_write: bool,
}

/// The opaque pass: its pixels replace those behind them in the buffers of the lighting, and
/// write their depth.
const OPAQUE: PassSettings = PassSettings {
    label: "opaque sprites",
    fragment: "opaque",
    targets: &LIGHTING_BUFFER_FORMATS,
    blend: None,
    depth_write: true,
};

/// The transparency pass: its pixels are blended over those behind them, and leave the depth
/// buffer to the opaque pixels.
const TRANSPARENT: PassSettings = PassSettings {
    label: "transparent sprites",
    fragment: "transparent",
    targets: &[HDR_FORMAT],
    // The images are not premultiplied.
    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
    depth_write: false,
};

/// The particles of [`Blend::Alpha`], in the transparency pass: blended as the semi-transparent
/// pixels of the sprites.
const ALPHA_PARTICLES: PassSettings = PassSettings {
    label: "alpha particles",
    fragment: "fragment",
    targets: TRANSPARENT.targets,
    blend: TRANSPARENT.blend,
    depth_write: false,
};

/// The particles of [`Blend::Additive`], in the transparency pass: their colour, weighed by their
/// opacity, is added to what is behind them, whose opacity is kept.
const ADDITIVE_PARTICLES: PassSettings = PassSettings {
    label: "additive particles",
    fragment: "fragment",
    targets: TRANSPARENT.targets,
    blend: Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }),
    depth_write: false,
};

/// What the pipelines of one shader share: the shader, the layout of its bind groups, and how it
/// reads its instances.
struct Pipelines<'a> {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// The attributes of an instance, as its vertex shader reads them.
    attributes: &'a [wgpu::VertexAttribute],
    /// The size of an instance, in bytes.
    instance_size: usize,
}

impl<'a> Pipelines<'a> {
    /// The pipelines of the WGSL shader `source`, labelled `label`, whose bind groups are
    /// `bind_group_layouts`, and whose instances of `instance_size` bytes hold `attributes`.
    fn new(
        device: &wgpu::Device,
        label: &str,
        source: &'static str,
        bind_group_layouts: &[&wgpu::BindGroupLayout],
        attributes: &'a [wgpu::VertexAttribute],
        instance_size: usize,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let bind_group_layouts: Vec<_> = bind_group_layouts.iter().copied().map(Some).collect();
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        });
        Self {
            shader,
            layout,
            attributes,
            instance_size,
        }
    }

    /// Creates the pipeline of `settings`, with the depth buffer.
    fn create(&self, device: &wgpu::Device, settings: &PassSettings) -> wgpu::RenderPipeline {
        let targets: Vec<_> = settings
            .targets
            .iter()
            .map(|&format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: settings.blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            })
            .collect();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(settings.label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: self.instance_size as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: self.attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(settings.depth_write),
                // The depth grows towards the camera. Of two pixels of equal depth, the one drawn
                // last is in front: the ties between sprites are broken before (see
                // `SpriteBatches`).
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(settings.fragment),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Begins a pass of the sprites into `targets`, each with its operations, and the depth buffer
/// `depth`, with its operations, or read only if `None`.
fn begin_pass<'encoder, const TARGETS: usize>(
    encoder: &'encoder mut wgpu::CommandEncoder,
    label: &str,
    targets: &[(&wgpu::TextureView, wgpu::Operations<wgpu::Color>); TARGETS],
    depth: &wgpu::TextureView,
    depth_ops: Option<wgpu::Operations<f32>>,
) -> wgpu::RenderPass<'encoder> {
    let color_attachments = targets.map(|(view, ops)| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops,
        })
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &color_attachments,
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops,
            stencil_ops: None,
        }),
        ..wgpu::RenderPassDescriptor::default()
    })
}

/// The depth buffer of the sprites, as large as the target.
struct DepthBuffer {
    /// Its size, in pixels.
    size: (u32, u32),
    view: wgpu::TextureView,
}

impl DepthBuffer {
    /// A depth buffer of `size` pixels.
    fn new(device: &wgpu::Device, (width, height): (u32, u32)) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // The lighting pass, the transparency pass and the reflections read it back, to find
            // the point of the world of each pixel, and to step rays through it.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            size: (width, height),
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }

    /// Creates the depth buffer again if the target is no longer `size` pixels, and returns
    /// whether it did.
    fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) -> bool {
        let resized = size != self.size;
        if resized {
            *self = Self::new(device, size);
        }
        resized
    }
}

/// A vertex buffer of instances of `T`, written once per frame.
///
/// It holds [`INITIAL_INSTANCES`] at first, and grows to the next power of two when a frame
/// draws more: a frame creates a buffer only when it draws more instances than any frame before.
pub(crate) struct InstanceBuffer<T> {
    label: &'static str,
    buffer: wgpu::Buffer,
    /// How many instances the buffer holds.
    capacity: usize,
    instance: PhantomData<T>,
}

impl<T: Pod> InstanceBuffer<T> {
    /// An instance buffer labelled `label`.
    pub(crate) fn new(device: &wgpu::Device, label: &'static str) -> Self {
        Self {
            label,
            buffer: Self::create(device, label, INITIAL_INSTANCES),
            capacity: INITIAL_INSTANCES,
            instance: PhantomData,
        }
    }

    /// Writes `instances` at the start of the buffer, grown first if it cannot hold them.
    pub(crate) fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[T]) {
        if instances.is_empty() {
            return;
        }
        if instances.len() > self.capacity {
            self.capacity = instances.len().next_power_of_two();
            self.buffer = Self::create(device, self.label, self.capacity);
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(instances));
    }

    /// The buffer, which the passes read the instances from.
    pub(crate) fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// Creates a buffer, labelled `label`, that holds `capacity` instances.
    fn create(device: &wgpu::Device, label: &str, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (capacity * size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
}

/// Converts an sRGB channel, as in an image, to the linear value the GPU blends with.
pub(crate) fn srgb_to_linear(channel: u8) -> f64 {
    let value = f64::from(channel) / f64::from(u8::MAX);
    if value <= SRGB_LINEAR_LIMIT {
        value / SRGB_LINEAR_SLOPE
    } else {
        ((value + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_GAMMA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_ends_stay_the_same() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(u8::MAX) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn srgb_middle_grey_is_darker_in_linear() {
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-4);
        assert!((srgb_to_linear(10) - 0.003_035).abs() < 1e-6);
    }

    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(SPRITE_SHADER);
    }

    #[test]
    fn particle_shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(PARTICLE_SHADER);
    }

    #[test]
    fn sprites_and_particles_map_their_depths_alike() {
        let depth = include_str!("depth.wgsl");
        for shader in [SPRITE_SHADER, PARTICLE_SHADER] {
            assert!(shader.starts_with(depth));
            assert_eq!(shader.matches("fn buffer_depth").count(), 1);
        }
    }
}
