//! How frames reach the screen: the surface's pixel format and its present mode (VSync).

use wgpu::{PresentMode, TextureFormat};

/// Present modes when VSync is off, most wanted first: `Immediate` shows each frame at once (it may tear),
/// `Mailbox` replaces a waiting frame without tearing; `Fifo` (VSync) is the last resort, always supported.
const NO_VSYNC_PREFERENCE: [PresentMode; 2] = [PresentMode::Immediate, PresentMode::Mailbox];

/// The present mode for VSync on or off, among those the surface `supports`.
///
/// VSync on is `Fifo`: frames wait for the display's refresh, never tear, and pace the loop to the display.
/// VSync off is the first of [`NO_VSYNC_PREFERENCE`] the surface supports, or `Fifo` if it supports neither.
pub(crate) fn present_mode(is_vsync_enabled: bool, supports: &[PresentMode]) -> PresentMode {
    if is_vsync_enabled {
        return PresentMode::Fifo;
    }
    NO_VSYNC_PREFERENCE
        .into_iter()
        .find(|mode| supports.contains(mode))
        .unwrap_or(PresentMode::Fifo)
}

/// The pixel format of the surface, among those it `supports` (most preferred first, as wgpu lists them):
/// the first sRGB one, so that shaders write linear colors and the hardware encodes them for the display;
/// otherwise the first one. `None` if the list is empty.
pub(crate) fn surface_format(supports: &[TextureFormat]) -> Option<TextureFormat> {
    supports
        .iter()
        .find(|format| format.has_srgb_suffix())
        .or_else(|| supports.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Present modes of a typical Vulkan surface on Windows.
    const ALL_MODES: [PresentMode; 4] = [
        PresentMode::Fifo,
        PresentMode::FifoRelaxed,
        PresentMode::Immediate,
        PresentMode::Mailbox,
    ];

    #[test]
    fn vsync_is_fifo() {
        assert_eq!(present_mode(true, &ALL_MODES), PresentMode::Fifo);
        assert_eq!(present_mode(true, &[PresentMode::Fifo]), PresentMode::Fifo);
    }

    #[test]
    fn no_vsync_prefers_immediate() {
        assert_eq!(present_mode(false, &ALL_MODES), PresentMode::Immediate);
    }

    #[test]
    fn no_vsync_falls_back_to_mailbox_then_fifo() {
        assert_eq!(
            present_mode(false, &[PresentMode::Fifo, PresentMode::Mailbox]),
            PresentMode::Mailbox
        );
        assert_eq!(present_mode(false, &[PresentMode::Fifo]), PresentMode::Fifo);
    }

    #[test]
    fn srgb_format_is_preferred() {
        assert_eq!(
            surface_format(&[TextureFormat::Bgra8Unorm, TextureFormat::Bgra8UnormSrgb]),
            Some(TextureFormat::Bgra8UnormSrgb)
        );
    }

    #[test]
    fn first_format_without_srgb() {
        assert_eq!(
            surface_format(&[TextureFormat::Rgba16Float, TextureFormat::Bgra8Unorm]),
            Some(TextureFormat::Rgba16Float)
        );
        assert_eq!(surface_format(&[]), None);
    }
}
