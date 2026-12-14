//! What the volumetric fog may cost (ADR 0080): the cells of its grid over the view, a setting of
//! [`RenderQuality`](crate::RenderQuality).

use std::fmt;

use fresnel_core::math::UVec3;
use serde::{Deserialize, Serialize};

/// What the volumetric fog may cost, a setting of [`RenderQuality`](crate::RenderQuality): `None` there turns it
/// off, and the mist of the [`Fog`](crate::Fog) volumes is then found in closed form, lit by the ambient light alone.
///
/// The light in the air (a torch's glow in the mist, a spot's cone, the sun's shafts) is found in a grid of cells
/// over the view: [`columns`](Self::columns) across the screen, [`rows`](Self::rows) down it, and
/// [`slices`](Self::slices) along the view, between the nearest and the farthest surfaces the frame shows. More cells
/// draw sharper shafts and cost more: each is lit by every light reaching its column.
///
/// ```
/// use fresnel_render::{QualityPreset, RenderQuality, VolumetricFogQuality};
///
/// // Medium, with High's grid.
/// let quality = RenderQuality {
///     volumetric_fog: Some(VolumetricFogQuality::default()),
///     ..QualityPreset::Medium.quality()
/// };
/// assert_eq!(quality.preset(), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VolumetricFogQuality {
    /// Cells across the screen, 1 at least.
    pub columns: u32,
    /// Cells down the screen, 1 at least.
    pub rows: u32,
    /// Cells along the view, from 1 to [`MAX_SLICES`](Self::MAX_SLICES).
    pub slices: u32,
}

impl VolumetricFogQuality {
    /// The most [`slices`](Self::slices): a column of cells is lit together, in the GPU's memory shared by a
    /// workgroup (`MAX_SLICES` in `shaders/volumetric_fog_blend.wgsl`).
    pub const MAX_SLICES: u32 = 128;
    /// Default [`columns`](Self::columns): High's, cells of 12 pixels a side at 1080p.
    pub const DEFAULT_COLUMNS: u32 = 160;
    /// Default [`rows`](Self::rows): High's, as many as columns over a 16:9 screen.
    pub const DEFAULT_ROWS: u32 = 90;
    /// Default [`slices`](Self::slices): High's.
    pub const DEFAULT_SLICES: u32 = 64;

    /// The cells the screen spans across and down, and the grid's along the view, within their bounds.
    pub(crate) fn cells(self) -> UVec3 {
        UVec3::new(self.columns, self.rows, self.slices.min(Self::MAX_SLICES)).max(UVec3::ONE)
    }
}

impl Default for VolumetricFogQuality {
    /// [`DEFAULT_COLUMNS`](Self::DEFAULT_COLUMNS) × [`DEFAULT_ROWS`](Self::DEFAULT_ROWS) ×
    /// [`DEFAULT_SLICES`](Self::DEFAULT_SLICES): High's.
    fn default() -> Self {
        Self {
            columns: Self::DEFAULT_COLUMNS,
            rows: Self::DEFAULT_ROWS,
            slices: Self::DEFAULT_SLICES,
        }
    }
}

impl fmt::Display for VolumetricFogQuality {
    /// As the profiling overlay and the logs show it: `160×90×64`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}×{}×{}", self.columns, self.rows, self.slices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_stay_within_their_bounds() {
        let quality = VolumetricFogQuality {
            columns: 0,
            rows: 45,
            slices: 1_000,
        };
        assert_eq!(
            quality.cells(),
            UVec3::new(1, 45, VolumetricFogQuality::MAX_SLICES)
        );
    }

    #[test]
    fn the_most_slices_are_the_shader_s() {
        assert!(
            include_str!("shaders/volumetric_fog_blend.wgsl").contains(&format!(
                "const MAX_SLICES: u32 = {}u;",
                VolumetricFogQuality::MAX_SLICES
            ))
        );
    }

    #[test]
    fn the_grid_describes_itself_in_a_few_characters() {
        assert_eq!(VolumetricFogQuality::default().to_string(), "160×90×64");
    }
}
