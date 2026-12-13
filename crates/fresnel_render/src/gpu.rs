//! The GPU device the engine renders with, and the report of its loss.

use std::sync::{Arc, OnceLock};

use fresnel_core::{debug, error};
use wgpu::{Adapter, Device, DeviceDescriptor, DeviceLostReason, Features, PollType, Queue};

use crate::block_on::block_on;
use crate::error::Error;
use crate::gpu_timer;

/// Name of the device in graphics debuggers and driver messages.
const DEVICE_LABEL: &str = "fresnel";
/// What the engine cannot render without: block-compressed textures (BC1 to BC7), in which sprites are packed
/// (ADR 0041), drawing into 11- and 10-bit floats, the G-buffer's emission (ADR 0042), and a 32-bit depth with a
/// stencil, the G-buffer's depth with the decals' mask (ADR 0081). Every GPU of the hardware targets has them
/// (ADR 0011).
const REQUIRED_FEATURES: Features = Features::TEXTURE_COMPRESSION_BC
    .union(Features::RG11B10UFLOAT_RENDERABLE)
    .union(Features::DEPTH32FLOAT_STENCIL8);

/// An open GPU device and its queue.
///
/// Requests the WebGPU default limits, block-compressed textures, drawing into 11- and 10-bit floats and a
/// 32-bit depth with a stencil: what the minimum hardware target supports (ADR 0011). Rendering features ask for more when they need it. With the `profiling` feature, also requests
/// timestamp queries when the GPU offers them, to time the render passes.
pub(crate) struct Gpu {
    pub(crate) adapter: Adapter,
    pub(crate) device: Device,
    pub(crate) queue: Queue,
    /// What the driver reported when the device was lost, set at most once by the device's callback.
    lost: Arc<OnceLock<String>>,
}

impl Gpu {
    /// Opens a device on `adapter`.
    ///
    /// # Errors
    ///
    /// [`Error::MissingFeature`] if the GPU cannot read block-compressed textures, draw into 11- and 10-bit
    /// floats or keep a stencil with a 32-bit depth, [`Error::Device`] if it refuses to open a device.
    pub(crate) fn open(adapter: Adapter) -> Result<Self, Error> {
        let missing = REQUIRED_FEATURES - adapter.features();
        if !missing.is_empty() {
            return Err(Error::MissingFeature {
                feature: format!("{missing:?}"),
            });
        }
        let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
            label: Some(DEVICE_LABEL),
            required_features: REQUIRED_FEATURES | gpu_timer::required_features(&adapter),
            ..DeviceDescriptor::default()
        }))
        .map_err(|source| Error::Device {
            source: Box::new(source),
        })?;
        let lost = Arc::new(OnceLock::new());
        let report = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            // `Destroyed` is the engine dropping the device on exit, not a failure.
            if reason != DeviceLostReason::Destroyed {
                error!("GPU device lost: {message}");
                // Only the first loss matters: the device does not come back.
                let _ = report.set(message);
            }
        });
        Ok(Self {
            adapter,
            device,
            queue,
            lost,
        })
    }

    /// Whether the device still works.
    ///
    /// # Errors
    ///
    /// [`Error::DeviceLost`] once the driver has reported the device lost.
    pub(crate) fn check(&self) -> Result<(), Error> {
        self.lost.get().map_or(Ok(()), |message| {
            Err(Error::DeviceLost {
                message: message.clone(),
            })
        })
    }

    /// Fires the callbacks of the work the GPU has completed, without waiting: what makes results sent back
    /// through readback buffers readable.
    pub(crate) fn poll(&self) {
        if let Err(error) = self.device.poll(PollType::Poll) {
            debug!("polling the GPU device failed: {error}");
        }
    }
}
