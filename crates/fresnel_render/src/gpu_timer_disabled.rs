//! GPU timings without the `profiling` feature: nothing is timed, no GPU feature is requested, and the calls
//! compile to nothing.

use wgpu::{
    Adapter, CommandEncoder, ComputePassTimestampWrites, Device, Features, Queue,
    RenderPassTimestampWrites,
};

/// No optional GPU feature: nothing is timed.
pub(crate) fn required_features(_adapter: &Adapter) -> Features {
    Features::empty()
}

/// Times nothing.
pub(crate) struct GpuTimer;

impl GpuTimer {
    pub(crate) fn new(_device: &Device, _queue: &Queue) -> Self {
        Self
    }

    #[inline]
    pub(crate) fn read_back(&mut self) {}

    #[inline]
    pub(crate) fn pass(&mut self, _name: &'static str) -> Option<RenderPassTimestampWrites<'_>> {
        None
    }

    #[inline]
    pub(crate) fn span_pass(
        &mut self,
        _name: &'static str,
        _index: usize,
        _count: usize,
    ) -> Option<RenderPassTimestampWrites<'_>> {
        None
    }

    #[inline]
    pub(crate) fn compute_pass(
        &mut self,
        _name: &'static str,
    ) -> Option<ComputePassTimestampWrites<'_>> {
        None
    }

    #[inline]
    pub(crate) fn resolve(&mut self, _encoder: &mut CommandEncoder) {}
}
