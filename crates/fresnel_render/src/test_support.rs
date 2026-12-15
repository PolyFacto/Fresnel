//! Helpers shared by the crate's tests: an app with the renderer's systems, frames, and content on disk.

use std::fs;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;
use std::time::Duration;

use fresnel_app::{App, AppSettings};
use fresnel_assets::VirtualFileSystem;
use fresnel_jobs::JobSystem;

use crate::adapter::{backends_from_env, create_instance};
use crate::block_on::block_on;
use crate::camera::{Camera, CameraAngle};
use crate::presentation::add_render_systems;
use crate::sprite_list::SpriteList;

mod points_shader;

pub(crate) use points_shader::{FIRST_FREE_BINDING, PointsShader, points_around_the_origin};

/// Tick rate of the tests: a tick lasts 20 ms, a whole number of nanoseconds.
const TICK_RATE_HZ: u32 = 50;
/// Half a tick at [`TICK_RATE_HZ`]: a frame that runs no tick, drawn halfway between two.
pub(crate) const HALF_TICK: Duration = Duration::from_millis(10);
/// Workers of the tests' job system: several, so that the parallel loops split.
const WORKERS: usize = 4;

pub(crate) fn jobs() -> JobSystem {
    JobSystem::with_worker_count(NonZeroUsize::new(WORKERS).expect("not zero"))
        .expect("the OS creates the worker threads")
}

/// An app with the renderer's systems, seen from `angle`.
pub(crate) fn app(angle: CameraAngle) -> App {
    let mut app = App::new(AppSettings {
        tick_rate_hz: NonZeroU32::new(TICK_RATE_HZ).expect("not zero"),
        ..AppSettings::new(0)
    });
    app.world_mut().insert_resource(Camera {
        angle,
        ..Camera::default()
    });
    add_render_systems(&mut app);
    app
}

/// Runs a frame of `app` lasting `duration`; returns the sprite list it prepared.
pub(crate) fn frame<'a>(app: &'a mut App, duration: Duration, jobs: &JobSystem) -> &'a SpriteList {
    app.frame(duration, jobs)
        .expect("the systems have their resources");
    app.world()
        .resource::<SpriteList>()
        .expect("added with the systems")
}

/// A GPU device for the tests running shaders: the machine's first GPU, a software one where it has none (lavapipe
/// on Linux, `mesa-vulkan-drivers`; WARP on Windows), as on the CI's machines. Panics without any: the tests
/// comparing shaders with the engine's Rust must not be skipped.
pub(crate) fn gpu_device() -> (wgpu::Device, wgpu::Queue) {
    let backends = backends_from_env().expect("`FRESNEL_GPU_BACKEND` names a supported API");
    let instance = create_instance(backends);
    let request = |force_fallback_adapter| {
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter,
            ..wgpu::RequestAdapterOptions::default()
        }))
    };
    let adapter = request(false).or_else(|_| request(true)).expect(
        "a GPU, or a software one: lavapipe (`mesa-vulkan-drivers`) on Linux, WARP on Windows",
    );
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .expect("the GPU opens a device")
}

/// A directory of test content on disk, emptied when created, under the system's temporary directory.
pub(crate) struct Content {
    pub(crate) root: PathBuf,
}

impl Content {
    /// The content of the test `test`, each test using its own name so tests can run in parallel.
    pub(crate) fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join("fresnel_render_tests").join(test);
        if root.exists() {
            fs::remove_dir_all(&root).expect("the previous run's content can be removed");
        }
        fs::create_dir_all(&root).expect("the content directory can be created");
        Self { root }
    }

    /// Writes `bytes` to the file at `path`, `/`-separated, creating its directories; returns its path on disk.
    pub(crate) fn file(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let physical = self.root.join(path);
        let parent = physical.parent().expect("a file lies in a directory");
        fs::create_dir_all(parent).expect("the file's directories can be created");
        fs::write(&physical, bytes).expect("the file can be written");
        physical
    }

    /// The content mounted as the only layer.
    pub(crate) fn mount(&self) -> VirtualFileSystem {
        let mut files = VirtualFileSystem::new();
        files
            .mount_directory("test", &self.root)
            .expect("test content can be mounted");
        files
    }
}
