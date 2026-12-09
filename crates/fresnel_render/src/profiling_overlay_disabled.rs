//! The profiling overlay without the `profiling` feature: there is nothing to show, and the calls compile to
//! nothing.

use fresnel_core::math::UVec2;
use wgpu::{CommandEncoder, Device, Queue, TextureFormat, TextureView};

use crate::anti_aliasing::AntiAliasing;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;

/// Shows nothing.
pub(crate) struct ProfilingOverlay;

impl ProfilingOverlay {
    pub(crate) fn new(
        _device: &Device,
        _queue: &Queue,
        _format: TextureFormat,
        _textures: &GpuTextures,
    ) -> Self {
        Self
    }

    #[inline]
    pub(crate) fn prepare(
        &mut self,
        _device: &Device,
        _queue: &Queue,
        _viewport: UVec2,
        _anti_aliasing: AntiAliasing,
    ) {
    }

    #[inline]
    pub(crate) fn draw(
        &self,
        _encoder: &mut CommandEncoder,
        _target: &TextureView,
        _timer: &mut GpuTimer,
    ) -> u32 {
        0
    }
}
