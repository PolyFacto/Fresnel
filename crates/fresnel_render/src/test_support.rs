//! Helpers of the tests: images written to a temporary folder, and a device on the software
//! adapter of the system, which draws without a GPU.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use fresnel_assets::{Asset, AssetConfig, Assets, DepthMap, Handle, Image, LoadState};
use fresnel_ecs::{Entity, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_spatial::{Position, SpatialConfig, SpatialIndex};
use tempfile::TempDir;

use crate::frame::FramePasses;
use crate::hdr::TonemapPass;
use crate::pass::SpritePass;
use crate::renderer::device_limits;
use crate::tests::as_lit;
use crate::{Line, PostProcess, RenderConfig, depth_map_sample};

/// The format of the targets of the tests: the one the colours of the images round-trip
/// through exactly.
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// How long a test waits for an image to load, or to reload.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// The pause between two updates of the assets while a test waits.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Bytes of one pixel of the targets.
const PIXEL_BYTES: u32 = 4;

/// Assets read from a temporary folder, deleted with them.
pub(crate) struct TestAssets {
    pub(crate) assets: Assets,
    pub(crate) folder: TempDir,
}

impl TestAssets {
    /// Assets with an empty temporary root folder, hot reload on.
    pub(crate) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
        let assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        Self { assets, folder }
    }

    /// Writes an RGBA image of `width` by `height` pixels, all of `color`, to `name`.
    pub(crate) fn write(&self, name: &str, width: u32, height: u32, color: [u8; 4]) {
        let pixels = color.repeat((width * height) as usize);
        self.write_pixels(name, width, height, &pixels);
    }

    /// Writes an RGBA image of `width` by `height` pixels to `name`.
    pub(crate) fn write_pixels(&self, name: &str, width: u32, height: u32, pixels: &[u8]) {
        write_png(&self.folder.path().join(name), width, height, pixels);
    }

    /// Writes a depth map of `width` by `height` samples to `name`, as a 16-bit grey PNG file.
    pub(crate) fn write_depth_map(&self, name: &str, width: u32, height: u32, samples: &[u16]) {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_be_bytes()).collect();
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&data).unwrap();
        }
        std::fs::write(self.folder.path().join(name), bytes).unwrap();
    }

    /// Writes a depth map of `width` by `height` samples to `name`, each one adding `tiles` of
    /// depth to its pixel.
    pub(crate) fn write_even_depth_map(&self, name: &str, width: u32, height: u32, tiles: f32) {
        let samples = vec![depth_map_sample(tiles); (width * height) as usize];
        self.write_depth_map(name, width, height, &samples);
    }

    /// Loads the image `name` and waits until it is loaded.
    pub(crate) fn load(&mut self, name: &str) -> Handle<Image> {
        self.load_as(name)
    }

    /// Loads the depth map `name` and waits until it is loaded.
    pub(crate) fn load_depth_map(&mut self, name: &str) -> Handle<DepthMap> {
        self.load_as(name)
    }

    /// Loads the asset `name` and waits until it is loaded.
    fn load_as<T: Asset>(&mut self, name: &str) -> Handle<T> {
        let handle = self.assets.load::<T>(name);
        let start = Instant::now();
        while self.assets.state(handle) == LoadState::Loading {
            assert!(start.elapsed() < LOAD_TIMEOUT, "{name} did not load");
            std::thread::sleep(POLL_INTERVAL);
            self.assets.update();
        }
        assert_eq!(self.assets.state(handle), LoadState::Loaded, "{name}");
        handle
    }

    /// Updates the assets until the update that reloads `handle` with `texel` as its first
    /// texel, so that the renderer sees it reloaded: the watcher may report the files written
    /// before it later, and their reloads come first.
    pub(crate) fn wait_image(&mut self, handle: Handle<Image>, texel: [u8; 4]) {
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < LOAD_TIMEOUT, "the image was not reloaded");
            std::thread::sleep(POLL_INTERVAL);
            self.assets.update();
            let reloaded = self.assets.reloaded::<Image>().any(|image| image == handle);
            let first = self
                .assets
                .get(handle)
                .map(|image| image.pixels()[..4].to_vec());
            if reloaded && first.as_deref() == Some(&texel[..]) {
                return;
            }
        }
    }

    /// Updates the assets until an update reloads an image or a depth map.
    pub(crate) fn wait_reload(&mut self) {
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < LOAD_TIMEOUT, "nothing was reloaded");
            std::thread::sleep(POLL_INTERVAL);
            self.assets.update();
            if self.assets.reloaded::<Image>().next().is_some()
                || self.assets.reloaded::<DepthMap>().next().is_some()
            {
                return;
            }
        }
    }
}

/// Inserts in `world` a spatial index of the positions of its entities, as the engine does at
/// the start of each frame.
pub(crate) fn index_positions(world: &mut World) {
    let positions: Vec<_> = world
        .query::<(Entity, &Position)>()
        .map(|(entity, position)| (entity, position.current))
        .collect();
    let mut index = SpatialIndex::new(SpatialConfig::default());
    index.rebuild(positions);
    world.insert_resource(index);
}

/// Encodes an 8-bit RGBA PNG file.
pub(crate) fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

/// A handle to an image, for the tests that do not draw it.
pub(crate) fn image_handle() -> Handle<Image> {
    TestAssets::new().assets.load::<Image>("missing.png")
}

/// A device on the software adapter of the system: WARP on Windows, lavapipe on Linux.
pub(crate) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Gpu {
    /// The device shared by every test, opened by the first one that asks for it.
    ///
    /// One device for all the tests, and not one each: the Vulkan loader of Linux is not safe
    /// when several instances are used from parallel threads. While one test listed the
    /// adapters of its instance, the loader closed a library in the middle of a call of another
    /// test on its device, which crashed the process (#53).
    pub(crate) fn shared() -> &'static Self {
        static GPU: OnceLock<Gpu> = OnceLock::new();
        GPU.get_or_init(Self::new)
    }

    /// A device on the most powerful GPU of the machine, which writes timestamps between the
    /// passes, to measure them.
    ///
    /// Its own instance: it is used only by the measures, which run alone.
    ///
    /// # Panics
    ///
    /// Panics if no adapter is found, or if it cannot write timestamps between the passes.
    pub(crate) fn timed() -> Self {
        let instance = crate::renderer::new_instance();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..wgpu::RequestAdapterOptions::default()
        }))
        .unwrap();
        let info = adapter.get_info();
        println!("measured on {} ({:?})", info.name, info.backend);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TIMESTAMP_QUERY
                | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            required_limits: device_limits(&adapter),
            ..wgpu::DeviceDescriptor::default()
        }))
        .expect("the adapter cannot write timestamps between the passes");
        Self { device, queue }
    }

    /// The device, for the measures.
    pub(crate) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue of the device, for the measures.
    pub(crate) fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    fn new() -> Self {
        let instance = crate::renderer::new_instance();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..wgpu::RequestAdapterOptions::default()
        }))
        .expect(
            "no software adapter: on Linux, install the Vulkan drivers of Mesa \
             (mesa-vulkan-drivers on Ubuntu)",
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: device_limits(&adapter),
            ..wgpu::DeviceDescriptor::default()
        }))
        .unwrap();
        Self { device, queue }
    }

    /// A sprite pass set up by `config`, to prepare sprites without drawing them.
    pub(crate) fn sprite_pass(&self, config: RenderConfig) -> SpritePass {
        SpritePass::new(&self.device, &self.queue, config)
    }

    /// The passes of a frame set up by `config`, drawing into the targets of the tests, as the
    /// renderer draws into the window.
    pub(crate) fn frame(&self, config: RenderConfig) -> FramePasses {
        FramePasses::new(&self.device, &self.queue, TARGET_FORMAT, config)
    }

    /// Prepares the sprites of `world` with `pass` for a target of `target_size` pixels, without
    /// drawing them.
    pub(crate) fn prepare(
        &self,
        pass: &mut SpritePass,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) {
        pass.forget_reloaded(assets);
        pass.prepare(&self.device, &self.queue, world, assets, target_size);
    }

    /// Sends the writes of the buffers prepared to the device and waits for them, so that the
    /// memory they were staged in is freed.
    pub(crate) fn flush(&self) {
        self.queue.submit([]);
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }

    /// Draws `world` with `frame` into a target of `target_size` pixels, and reads it back.
    pub(crate) fn draw(
        &self,
        frame: &mut FramePasses,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) -> Pixels {
        self.draw_with_lines(frame, &[], world, assets, target_size)
    }

    /// Draws `world`, then `lines` over it, with `frame`, as the renderer does, into a target of
    /// `target_size` pixels, and reads it back.
    pub(crate) fn draw_with_lines(
        &self,
        frame: &mut FramePasses,
        lines: &[Line],
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) -> Pixels {
        frame.forget_reloaded(assets);
        frame.prepare(&self.device, &self.queue, world, assets, lines, target_size);
        self.record_and_read(target_size, |encoder, target| frame.encode(encoder, target))
    }

    /// Tonemaps one pixel of each HDR colour of `colors`, in linear values, with `tonemap`, and
    /// reads the pixels back.
    pub(crate) fn tonemap(&self, tonemap: &mut TonemapPass, colors: &[[f64; 3]]) -> Vec<[u8; 4]> {
        colors
            .iter()
            .map(|&color| {
                self.post_process(tonemap, &PostProcess::default(), color, (1, 1))
                    .at(0, 0)
            })
            .collect()
    }

    /// Fills an HDR target of `size` pixels with the HDR colour `color`, in linear values, then
    /// tonemaps it with `tonemap` and the effects of `post`, and reads it back.
    pub(crate) fn post_process(
        &self,
        tonemap: &mut TonemapPass,
        post: &PostProcess,
        [r, g, b]: [f64; 3],
        size: (u32, u32),
    ) -> Pixels {
        tonemap.fit(&self.device, size);
        tonemap.prepare(&self.device, &self.queue, post);
        self.record_and_read(size, |encoder, target| {
            // Clearing the HDR target writes any value, even above 1.
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: tonemap.source(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..wgpu::RenderPassDescriptor::default()
            }));
            tonemap.encode(encoder, target);
        })
    }

    /// The tonemapping into the targets of the tests.
    pub(crate) fn tonemap_pass(&self) -> TonemapPass {
        TonemapPass::new(&self.device, TARGET_FORMAT)
    }

    /// Records with `record` the drawing into a target of `width` by `height` pixels, submits it,
    /// and reads the target back.
    fn record_and_read(
        &self,
        (width, height): (u32, u32),
        record: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView),
    ) -> Pixels {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test target"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let row_bytes = (width * PIXEL_BYTES).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test readback"),
            size: u64::from(row_bytes * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        record(&mut encoder, &view);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: None,
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);

        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.unwrap());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let pixels = mapped
            .chunks(row_bytes as usize)
            .flat_map(|row| &row[..(width * PIXEL_BYTES) as usize])
            .copied()
            .collect();
        Pixels {
            width,
            bytes: pixels,
            as_lit: true,
        }
    }
}

/// The pixels of a target, read back.
pub(crate) struct Pixels {
    width: u32,
    bytes: Vec<u8>,
    /// Whether a pixel one away from a lit colour of the tests is read as that colour.
    as_lit: bool,
}

impl Pixels {
    /// The same pixels, read as they are: for the tests that compare them with a formula,
    /// within their own tolerance.
    pub(crate) fn exact(self) -> Self {
        Self {
            as_lit: false,
            ..self
        }
    }

    /// The colour of the pixel `(x, y)`: red, green, blue and alpha, given as the lit colour of
    /// the tests it is one away from, if any (see [`as_lit`]), unless they are
    /// [`exact`](Self::exact).
    pub(crate) fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * self.width + x) * PIXEL_BYTES) as usize;
        let pixel = self.bytes[start..start + PIXEL_BYTES as usize]
            .try_into()
            .unwrap();
        if self.as_lit { as_lit(pixel) } else { pixel }
    }

    /// The colours of the pixels of the row `y`, from `x` included to `end` excluded.
    pub(crate) fn row(&self, y: u32, x: std::ops::Range<u32>) -> Vec<[u8; 4]> {
        x.map(|x| self.at(x, y)).collect()
    }
}

/// Checks that the WGSL shader `source` is valid, without a GPU.
pub(crate) fn assert_valid_wgsl(source: &str) {
    let module = naga::front::wgsl::parse_str(source).unwrap();
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap();
}
