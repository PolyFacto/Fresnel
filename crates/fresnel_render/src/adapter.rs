//! Which GPU renders, through which graphics API (ADR 0024).

use std::env;

use fresnel_core::{debug, info};
use wgpu::{
    Adapter, Backend, BackendOptions, Backends, DeviceType, Dx12BackendOptions, Dx12Compiler,
    Instance, InstanceDescriptor, Surface,
};

use crate::block_on::block_on;
use crate::error::Error;

/// Environment variable restricting the graphics APIs the engine may use: `vulkan` or `dx12`. Unset, every API
/// of the platform is a candidate, Vulkan first.
pub(crate) const BACKEND_VARIABLE: &str = "FRESNEL_GPU_BACKEND";

/// The graphics APIs the engine renders through: Vulkan on every platform, DX12 as Windows' fallback.
/// `Instance` ignores the APIs a platform lacks.
const SUPPORTED_BACKENDS: Backends = Backends::VULKAN.union(Backends::DX12);

/// The entry point to the graphics APIs of `backends`.
///
/// DX12 compiles shaders with FXC, which ships with Windows. wgpu's default would use DXC if a
/// `dxcompiler.dll` is found on the `PATH` (the Vulkan SDK installs one): an unmatched or incomplete copy (no
/// `dxil.dll` beside it) makes opening the GPU fail. Whether to ship DXC is decided when a shader needs it
/// (ADR 0024).
pub(crate) fn create_instance(backends: Backends) -> Instance {
    Instance::new(InstanceDescriptor {
        backends,
        backend_options: BackendOptions {
            dx12: Dx12BackendOptions {
                shader_compiler: Dx12Compiler::Fxc,
                ..Dx12BackendOptions::default()
            },
            ..BackendOptions::default()
        },
        ..InstanceDescriptor::new_without_display_handle()
    })
}

/// The graphics APIs [`BACKEND_VARIABLE`] allows, or [`SUPPORTED_BACKENDS`] if it is unset.
///
/// # Errors
///
/// [`Error::UnknownBackend`] if the variable names no supported API.
pub(crate) fn backends_from_env() -> Result<Backends, Error> {
    backends_from(env::var(BACKEND_VARIABLE).ok().as_deref())
}

/// The graphics APIs a value of [`BACKEND_VARIABLE`] allows (`None`: unset).
fn backends_from(value: Option<&str>) -> Result<Backends, Error> {
    let Some(value) = value else {
        return Ok(SUPPORTED_BACKENDS);
    };
    match value.trim().to_ascii_lowercase().as_str() {
        "vulkan" => Ok(Backends::VULKAN),
        "dx12" => Ok(Backends::DX12),
        _ => Err(Error::UnknownBackend {
            name: value.to_owned(),
        }),
    }
}

/// The best GPU among those of `backends` that can present to `surface`, as [`rank`] orders them.
///
/// Every candidate is logged at debug level, the chosen one at info level.
///
/// # Errors
///
/// [`Error::NoAdapter`] if no GPU of `backends` can present to `surface`.
pub(crate) fn choose_adapter(
    instance: &Instance,
    backends: Backends,
    surface: &Surface<'_>,
) -> Result<Adapter, Error> {
    let adapters: Vec<Adapter> = block_on(instance.enumerate_adapters(backends))
        .into_iter()
        .filter(|adapter| adapter.is_surface_supported(surface))
        .collect();
    for adapter in &adapters {
        let gpu = adapter.get_info();
        debug!(
            "GPU candidate: {} ({:?}, {})",
            gpu.name, gpu.device_type, gpu.backend
        );
    }
    let adapter = adapters
        .into_iter()
        .min_by_key(|adapter| {
            let gpu = adapter.get_info();
            rank(gpu.device_type, gpu.backend)
        })
        .ok_or(Error::NoAdapter)?;
    let gpu = adapter.get_info();
    // Vulkan names the driver and gives its version apart; DX12 gives the version alone.
    let driver = format!("{} {}", gpu.driver, gpu.driver_info);
    info!(
        "GPU: {} ({:?}, {}), driver {}",
        gpu.name,
        gpu.device_type,
        gpu.backend,
        driver.trim()
    );
    Ok(adapter)
}

/// Kinds of GPU, most wanted first. A software rasterizer comes last: only if nothing else can present.
const DEVICE_PREFERENCE: [DeviceType; 5] = [
    DeviceType::DiscreteGpu,
    DeviceType::IntegratedGpu,
    DeviceType::VirtualGpu,
    DeviceType::Other,
    DeviceType::Cpu,
];

/// Graphics APIs, most wanted first: Vulkan, the same as on Linux and the Steam Deck, then DX12.
const BACKEND_PREFERENCE: [Backend; 2] = [Backend::Vulkan, Backend::Dx12];

/// Where a GPU stands in the engine's preference, lower first: the kind of GPU decides (a discrete GPU through
/// any API beats an integrated one), then the API.
fn rank(device_type: DeviceType, backend: Backend) -> (usize, usize) {
    (
        position(&DEVICE_PREFERENCE, device_type),
        position(&BACKEND_PREFERENCE, backend),
    )
}

/// Where `item` stands in `preference`, or after every listed item if it is not listed.
fn position<T: PartialEq>(preference: &[T], item: T) -> usize {
    preference
        .iter()
        .position(|listed| *listed == item)
        .unwrap_or(preference.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_variable_allows_vulkan_and_dx12() {
        assert_eq!(backends_from(None).ok(), Some(SUPPORTED_BACKENDS));
    }

    #[test]
    fn variable_names_one_api_whatever_its_case() {
        assert_eq!(backends_from(Some("vulkan")).ok(), Some(Backends::VULKAN));
        assert_eq!(backends_from(Some(" DX12 ")).ok(), Some(Backends::DX12));
    }

    #[test]
    fn unknown_api_is_an_error() {
        assert!(matches!(
            backends_from(Some("opengl")),
            Err(Error::UnknownBackend { name }) if name == "opengl"
        ));
    }

    #[test]
    fn discrete_gpu_beats_integrated_whatever_the_api() {
        assert!(
            rank(DeviceType::DiscreteGpu, Backend::Dx12)
                < rank(DeviceType::IntegratedGpu, Backend::Vulkan)
        );
    }

    #[test]
    fn vulkan_beats_dx12_on_the_same_gpu() {
        assert!(
            rank(DeviceType::DiscreteGpu, Backend::Vulkan)
                < rank(DeviceType::DiscreteGpu, Backend::Dx12)
        );
    }

    #[test]
    fn software_rasterizer_comes_last() {
        for device_type in [
            DeviceType::DiscreteGpu,
            DeviceType::IntegratedGpu,
            DeviceType::VirtualGpu,
            DeviceType::Other,
        ] {
            assert!(rank(device_type, Backend::Dx12) < rank(DeviceType::Cpu, Backend::Vulkan));
        }
    }

    #[test]
    fn unlisted_api_comes_after_listed_ones() {
        assert!(
            rank(DeviceType::DiscreteGpu, Backend::Dx12)
                < rank(DeviceType::DiscreteGpu, Backend::Gl)
        );
    }
}
