//! The fitted tables, as `fresnel_render` reads them: two textures of [`TABLE_SIZE`] × [`TABLE_SIZE`] texels of
//! half floats, rows by roughness, columns by √(1 − cos θ) of the view (`AREA_LIGHT_TABLES` in its
//! `lighting_pass.rs`, `area_light.wgsl`).

use std::fs;
use std::path::Path;

use fresnel_core::math::DMat3;

use super::half::to_f16_bits;
use crate::error::Error;

/// Cells along each side of the tables.
pub(crate) const TABLE_SIZE: usize = 64;

/// The file of the matrices: four values a texel (`Rgba16Float`), each cell's inverse matrix divided by its middle
/// value, which leaves four: the first row's first and last values, then the last row's.
pub(crate) const MATRIX_FILE: &str = "matrix.bin";
/// The file of the magnitudes: two values a texel (`Rg16Float`), each cell's magnitude, then its Fresnel part.
pub(crate) const AMPLITUDE_FILE: &str = "amplitude.bin";

/// A cell of the tables, for a roughness and an angle of view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cell {
    /// The inverse of the matrix turning a cosine distribution into the shape of the BRDF's reflection, in the frame
    /// whose X runs towards the view and Z along the normal.
    pub(crate) inverse: DMat3,
    /// The reflection's directional albedo, Fresnel taken as 1.
    pub(crate) magnitude: f64,
    /// The part of the albedo weighed by Fresnel's rise, `(1 − v·h)⁵`.
    pub(crate) fresnel: f64,
}

impl Cell {
    /// Its matrix as the matrix texture holds it: the inverse divided by its middle value, its four values that are
    /// not 0 or 1.
    pub(crate) fn matrix_texel(&self) -> [f64; 4] {
        let inverse = self.inverse * (1.0 / self.inverse.y_axis.y);
        [
            inverse.x_axis.x,
            inverse.z_axis.x,
            inverse.x_axis.z,
            inverse.z_axis.z,
        ]
    }
}

/// Every cell of the tables, row by row.
pub(crate) struct Table {
    pub(crate) cells: Vec<Cell>,
}

impl Table {
    /// The roughness of the cells of `row`: from 0 to 1.
    pub(crate) fn roughness(row: usize) -> f64 {
        row as f64 / (TABLE_SIZE - 1) as f64
    }

    /// The cosine of the view of the cells of `column`: their √(1 − cos θ) runs from 0 to 1.
    pub(crate) fn cos_view(column: usize) -> f64 {
        let along = column as f64 / (TABLE_SIZE - 1) as f64;
        1.0 - along * along
    }

    /// Writes its two files into `directory`.
    pub(crate) fn write(&self, directory: &Path) -> Result<(), Error> {
        let matrices = self.cells.iter().flat_map(Cell::matrix_texel);
        let amplitudes = self
            .cells
            .iter()
            .flat_map(|cell| [cell.magnitude, cell.fresnel]);
        write_halves(&directory.join(MATRIX_FILE), matrices)?;
        write_halves(&directory.join(AMPLITUDE_FILE), amplitudes)
    }
}

/// Writes `values` into `path` as half floats, in the GPU's byte order (little-endian).
fn write_halves(path: &Path, values: impl Iterator<Item = f64>) -> Result<(), Error> {
    let bytes: Vec<u8> = values
        .flat_map(|value| to_f16_bits(value as f32).to_le_bytes())
        .collect();
    fs::write(path, bytes).map_err(|source| Error::WriteOutput {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_run_by_roughness_and_columns_from_facing_to_grazing() {
        assert!(Table::roughness(0).abs() < f64::EPSILON);
        assert!((Table::roughness(TABLE_SIZE - 1) - 1.0).abs() < f64::EPSILON);
        assert!((Table::cos_view(0) - 1.0).abs() < f64::EPSILON);
        assert!(Table::cos_view(TABLE_SIZE - 1).abs() < f64::EPSILON);
    }

    #[test]
    fn a_matrix_texel_holds_the_inverse_divided_by_its_middle() {
        let inverse = DMat3::from_cols_array(&[2.0, 0.0, 6.0, 0.0, 4.0, 0.0, 8.0, 0.0, 10.0]);
        let cell = Cell {
            inverse,
            ..Cell::default()
        };
        assert_eq!(cell.matrix_texel(), [0.5, 2.0, 1.5, 2.5]);
    }
}
