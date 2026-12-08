//! The GPU device the engine renders with, and the report of its loss.

use std::sync::{Arc, OnceLock};

use fresnel_core::error;
use wgpu::{Adapter, Device, DeviceDescriptor, DeviceLostReason, Queue};

use crate::block_on::block_on;
use crate::error::Error;
use crate::gpu_timer;

/// Name of the device in graphics debuggers and driver messages.
const DEVICE_LABEL: &str = "fresnel";

/// An open GPU device and its queue.
///
/// Requests the WebGPU default limits and no optional feature: what the minimum hardware target supports
/// (ADR 0011). Rendering features ask for more when they need it. With the `profiling` feature, also requests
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
    /// [`Error::Device`] if the GPU refuses to open one.
    pub(crate) fn open(adapter: Adapter) -> Result<Self, Error> {
        let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
            label: Some(DEVICE_LABEL),
            required_features: gpu_timer::required_features(&adapter),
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
}
