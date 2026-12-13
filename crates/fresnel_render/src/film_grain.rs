//! The film grain of the frame (ADR 0080): noise of each frame over the encoded picture, added by whichever pass
//! dithers it into the surface (`shaders/film_grain.wgsl`), so that the edge anti-aliasing never smooths it.

use bytemuck::{Pod, Zeroable};
use wgpu::{BindGroup, BindGroupLayout, Device, Queue, ShaderStages};

use crate::uniform::Uniform;

/// The film grain as the shaders read it (`FilmGrain` in `shaders/film_grain.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuFilmGrain {
    /// The most the grain moves a pixel's encoded brightness, each way.
    strength: f32,
    /// The frame's number, which the noise is hashed with.
    seed: u32,
}

/// The film grain's buffer, and the frames counted, each grained anew.
pub(crate) struct FilmGrain {
    uniform: Uniform<GpuFilmGrain>,
    frame: u32,
}

impl FilmGrain {
    pub(crate) fn new(device: &Device) -> Self {
        Self {
            uniform: Uniform::new(device, "render.film_grain", ShaderStages::FRAGMENT),
            frame: 0,
        }
    }

    /// Sets the next frame's grain, of `strength` ([`FramePostProcess::film_grain`](crate::FramePostProcess)):
    /// noise of its own.
    pub(crate) fn prepare(&mut self, queue: &Queue, strength: f32) {
        self.frame = self.frame.wrapping_add(1);
        self.uniform.write(
            queue,
            &GpuFilmGrain {
                strength,
                seed: self.frame,
            },
        );
    }

    /// How the passes adding the grain declare it, in the group their shader's `FILM_GRAIN_GROUP` says.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        self.uniform.layout()
    }

    /// The grain's group, to set where the pass declares it.
    pub(crate) fn bind_group(&self) -> &BindGroup {
        self.uniform.bind_group()
    }
}
