//! What the measuring demos read in the frames' profiles (`LastFrameProfile`): the frame's real duration, the
//! GPU's time for each of the renderer's passes and for the whole frame (measured a few frames late), added up over
//! the frames of a step, then given per frame.

use fresnel_core::profile::FrameProfile;

/// The counter of the GPU's time for a frame.
const GPU_FRAME_COUNTER: &str = "render.gpu_frame_ns";
/// Nanoseconds in a millisecond.
const NANOS_PER_MILLI: f64 = 1e6;

/// A pass of the renderer, timed on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    GBuffer,
    /// The decals laid on the G-buffer, the copy of its normals before them aside.
    Decals,
    LightCulling,
    Shadows,
    /// The volumetric fog's cells, lit.
    VolumetricFog,
    /// The screen-space reflections: the depth brought down for the rays, the rays, then their gathering at the
    /// screen's resolution.
    ReflectionDepths,
    ReflectionRays,
    ReflectionGathering,
    Lighting,
    /// The temporal anti-aliasing (before the bloom) or the edge anti-aliasing (after the output): one or the other
    /// runs.
    AntiAliasing,
    Bloom,
    Output,
}

impl Pass {
    pub const ALL: [Self; 12] = [
        Self::GBuffer,
        Self::Decals,
        Self::LightCulling,
        Self::Shadows,
        Self::VolumetricFog,
        Self::ReflectionDepths,
        Self::ReflectionRays,
        Self::ReflectionGathering,
        Self::Lighting,
        Self::AntiAliasing,
        Self::Bloom,
        Self::Output,
    ];

    /// The GPU zones the pass is timed as.
    fn zones(self) -> &'static [&'static str] {
        match self {
            Self::GBuffer => &["render.gbuffer"],
            Self::Decals => &["render.decals"],
            Self::LightCulling => &["render.light_culling"],
            Self::Shadows => &["render.shadows"],
            Self::VolumetricFog => &["render.volumetric_fog"],
            Self::ReflectionDepths => &["render.reflections.depths"],
            Self::ReflectionRays => &["render.reflections.trace"],
            Self::ReflectionGathering => &["render.reflections.gather"],
            Self::Lighting => &["render.lighting"],
            Self::AntiAliasing => &["render.taa", "render.anti_aliasing"],
            Self::Bloom => &["render.bloom"],
            Self::Output => &["render.output"],
        }
    }

    /// How the pass is named in the tables' headings.
    pub fn heading(self) -> &'static str {
        match self {
            Self::GBuffer => "`render.gbuffer` (ms)",
            Self::Decals => "`render.decals` (ms)",
            Self::LightCulling => "`render.light_culling` (ms)",
            Self::Shadows => "`render.shadows` (ms)",
            Self::VolumetricFog => "`render.volumetric_fog` (ms)",
            Self::ReflectionDepths => "`render.reflections.depths` (ms)",
            Self::ReflectionRays => "`render.reflections.trace` (ms)",
            Self::ReflectionGathering => "`render.reflections.gather` (ms)",
            Self::Lighting => "`render.lighting` (ms)",
            Self::AntiAliasing => "`render.taa` or `render.anti_aliasing` (ms)",
            Self::Bloom => "`render.bloom` (ms)",
            Self::Output => "`render.output` (ms)",
        }
    }
}

/// The measured frames of a step, added up, in nanoseconds unless said otherwise.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSamples {
    frames: u32,
    frame_secs: f64,
    passes: [u64; Pass::ALL.len()],
    /// Frames whose profile held the GPU's time, and that time.
    gpu_frames: u32,
    gpu_frame: u64,
}

impl FrameSamples {
    /// Adds a frame of `profile`, which lasted `frame_secs`.
    pub fn add(&mut self, profile: &FrameProfile, frame_secs: f32) {
        self.frames += 1;
        self.frame_secs += f64::from(frame_secs);
        for (total, pass) in self.passes.iter_mut().zip(Pass::ALL) {
            *total += profile
                .gpu_zones()
                .iter()
                .filter(|zone| pass.zones().contains(&zone.name()))
                .map(|zone| zone.duration_nanos())
                .sum::<u64>();
        }
        if let Some(nanos) = profile.counter(GPU_FRAME_COUNTER) {
            self.gpu_frame += nanos;
            self.gpu_frames += 1;
        }
    }

    /// Frames added, at least one: what the totals are divided by.
    pub fn frames(&self) -> f64 {
        f64::from(self.frames.max(1))
    }

    /// The real duration of a frame, on average, in milliseconds.
    pub fn frame_millis(&self) -> f64 {
        self.frame_secs * 1e3 / self.frames()
    }

    /// The GPU's time for `pass`, per frame, in milliseconds.
    pub fn pass_millis(&self, pass: Pass) -> f64 {
        per_frame_millis(self.passes[pass as usize], self.frames())
    }

    /// The GPU's time for a whole frame, on average, in milliseconds.
    pub fn gpu_frame_millis(&self) -> f64 {
        per_frame_millis(self.gpu_frame, f64::from(self.gpu_frames.max(1)))
    }

    /// The GPU's time of every pass, per frame, as cells of a Markdown table row: `| 0.012 | 0.034 | …`.
    pub fn pass_cells(&self) -> String {
        Pass::ALL
            .iter()
            .map(|&pass| format!(" {:.3} |", self.pass_millis(pass)))
            .collect()
    }
}

/// `nanos` over `count` frames, per frame, in milliseconds.
pub fn per_frame_millis(nanos: u64, count: f64) -> f64 {
    nanos as f64 / count / NANOS_PER_MILLI
}

/// The headings of [`FrameSamples::pass_cells`]'s columns, and the line under them: `| a | b |` and `|---|---|`.
pub fn pass_headings() -> (String, String) {
    let headings = Pass::ALL
        .iter()
        .map(|pass| format!(" {} |", pass.heading()))
        .collect();
    (headings, "---|".repeat(Pass::ALL.len()))
}
