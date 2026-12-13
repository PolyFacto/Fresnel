//! Linearly transformed cosines fitted to the engine's BRDF (Heitz, Dupuy, Hill and Neubelt, "Real-Time
//! Polygonal-Light Shading with Linearly Transformed Cosines", 2016): for each roughness and angle of view, the
//! matrix turning a cosine distribution into the shape of the BRDF's reflection, the reflection's magnitude, and the
//! part of it Fresnel's rise at grazing angles weighs.

use std::f64::consts::PI;

use fresnel_core::math::{DMat3, DVec2, DVec3};
use fresnel_jobs::JobSystem;

use super::brdf;
use super::table::{Cell, TABLE_SIZE, Table};

/// Samples along each side of the grids estimating the fit's error, drawn from both distributions.
const ERROR_SAMPLES: usize = 32;
/// Samples along each side of the grid estimating the reflection's magnitude and average direction.
const MOMENT_SAMPLES: usize = 128;
/// Steps of the simplex search for each cell.
const SEARCH_STEPS: usize = 100;
/// How far the simplex search first looks from its starting point.
const SEARCH_START_SIZE: f64 = 0.05;
/// The search stops once its points' errors differ by less than this share of the best.
const SEARCH_TOLERANCE: f64 = 1e-9;
/// Smallest error the search's stopping test divides by.
const MIN_SEARCH_ERROR: f64 = 1e-30;
/// Smallest scale of the cosine distribution along an axis: keeps the matrix invertible.
const MIN_SCALE: f64 = 1e-7;
/// Smallest cosine of the view a cell is fitted at: grazing views stay above the horizon.
const MIN_COS_VIEW: f64 = 1e-4;

/// Fits every cell of the tables, a row of roughness per job of `jobs`.
pub(super) fn fit(jobs: &JobSystem) -> Table {
    let mut cells = vec![Cell::default(); TABLE_SIZE * TABLE_SIZE];
    jobs.parallel_for_mut(&mut cells, TABLE_SIZE, |first, row| {
        fit_row(first / TABLE_SIZE, row);
    });
    Table { cells }
}

/// Fits the cells of row `row` (by roughness), from the view along the normal to grazing views: each cell's search
/// starts from the previous one's fit.
fn fit_row(row: usize, cells: &mut [Cell]) {
    let mut previous = None;
    for (column, cell) in cells.iter_mut().enumerate() {
        let (lobe, fitted) = fit_cell(row, column, previous);
        previous = Some(lobe);
        *cell = fitted;
    }
}

/// Fits the cell at `row` and `column`, searching from `previous`, the fit of the cell before it in its row: the
/// lobe found, and the cell.
fn fit_cell(row: usize, column: usize, previous: Option<CosineLobe>) -> (CosineLobe, Cell) {
    let alpha = brdf::alpha(Table::roughness(row));
    let cos_view = Table::cos_view(column).max(MIN_COS_VIEW);
    let to_view = DVec3::new((1.0 - cos_view * cos_view).sqrt(), 0.0, cos_view);
    let moments = Moments::of(to_view, alpha);
    let start = previous.unwrap_or(CosineLobe {
        scale: DVec2::splat(alpha),
        skew: 0.0,
        frame: DMat3::IDENTITY,
    });
    let lobe = CosineLobe {
        frame: frame_around(moments.direction),
        ..start
    }
    .fitted(to_view, alpha, moments.magnitude, column == 0);
    let cell = Cell {
        inverse: lobe.matrix().inverse(),
        magnitude: moments.magnitude,
        fresnel: moments.fresnel,
    };
    (lobe, cell)
}

/// The frame whose Z is `direction` (in the plane of X and Z), its Y the world's.
fn frame_around(direction: DVec3) -> DMat3 {
    let y = DVec3::Y;
    DMat3::from_cols(y.cross(direction), y, direction)
}

/// What the BRDF reflects towards a view, Fresnel taken as 1: how much, the share Fresnel's rise weighs, and the
/// average direction of the light reflected.
struct Moments {
    /// The reflection's directional albedo: the integral of the BRDF times the cosine.
    magnitude: f64,
    /// The integral of the BRDF times the cosine times `(1 − v·h)⁵`.
    fresnel: f64,
    /// The average direction of the reflected light, projected in the plane of the view and the normal.
    direction: DVec3,
}

impl Moments {
    /// The moments towards `to_view` at `alpha`, by importance sampling.
    fn of(to_view: DVec3, alpha: f64) -> Self {
        let mut magnitude = 0.0;
        let mut fresnel = 0.0;
        let mut direction = DVec3::ZERO;
        for random in grid(MOMENT_SAMPLES) {
            let to_light = brdf::sample(to_view, alpha, random);
            let density = brdf::sample_density(to_view, to_light, alpha);
            if density > 0.0 {
                let weight = brdf::reflected(to_view, to_light, alpha) / density;
                magnitude += weight;
                fresnel += weight * brdf::fresnel_weight(to_view, to_light);
                direction += to_light * weight;
            }
        }
        let count = (MOMENT_SAMPLES * MOMENT_SAMPLES) as f64;
        Self {
            magnitude: magnitude / count,
            fresnel: fresnel / count,
            direction: DVec3::new(direction.x, 0.0, direction.z).normalize(),
        }
    }
}

/// The points of a regular grid of `side` × `side` over the unit square, at the cells' centers.
fn grid(side: usize) -> impl Iterator<Item = DVec2> {
    let step = 1.0 / side as f64;
    (0..side).flat_map(move |row| {
        (0..side)
            .map(move |column| DVec2::new((column as f64 + 0.5) * step, (row as f64 + 0.5) * step))
    })
}

/// A cosine distribution turned by a matrix: scaled along X and Y, skewed along X as Z rises, then turned into
/// `frame`.
#[derive(Clone, Copy, Debug)]
pub(super) struct CosineLobe {
    pub(super) scale: DVec2,
    pub(super) skew: f64,
    pub(super) frame: DMat3,
}

impl CosineLobe {
    /// The matrix turning the cosine distribution into this one.
    pub(super) fn matrix(&self) -> DMat3 {
        let shape = DMat3::from_cols(
            DVec3::new(self.scale.x, 0.0, 0.0),
            DVec3::new(0.0, self.scale.y, 0.0),
            DVec3::new(self.skew, 0.0, 1.0),
        );
        self.frame * shape
    }

    /// The lobe of the least error against the BRDF's reflection towards `to_view` at `alpha`, of `magnitude`,
    /// searched from this one; `is_round` keeps it the same along X and Y and unskewed (the view along the normal).
    fn fitted(self, to_view: DVec3, alpha: f64, magnitude: f64, is_round: bool) -> Self {
        let lobe = |parameters: [f64; 3]| {
            let x = parameters[0].max(MIN_SCALE);
            let (y, skew) = if is_round {
                (x, 0.0)
            } else {
                (parameters[1].max(MIN_SCALE), parameters[2])
            };
            Self {
                scale: DVec2::new(x, y),
                skew,
                ..self
            }
        };
        let best = minimize(
            |parameters| lobe(parameters).error(to_view, alpha, magnitude),
            [self.scale.x, self.scale.y, self.skew],
        );
        lobe(best)
    }

    /// How far it lies from the BRDF's reflection towards `to_view` at `alpha` once scaled by `magnitude`: the error
    /// cubed over the sum of both densities, integrated by sampling both (Heitz et al.'s measure).
    fn error(&self, to_view: DVec3, alpha: f64, magnitude: f64) -> f64 {
        let matrix = self.matrix();
        let inverse = matrix.inverse();
        let determinant = matrix.determinant().abs();
        let mut total = 0.0;
        for random in grid(ERROR_SAMPLES) {
            for to_light in [
                sample_cosine(matrix, random),
                brdf::sample(to_view, alpha, random),
            ] {
                let reflected = brdf::reflected(to_view, to_light, alpha);
                let density = density(inverse, determinant, to_light);
                let both = density + brdf::sample_density(to_view, to_light, alpha);
                if both > 0.0 {
                    let error = (reflected - magnitude * density).abs();
                    total += error * error * error / both;
                }
            }
        }
        total / (ERROR_SAMPLES * ERROR_SAMPLES) as f64
    }
}

/// The density towards `direction` of the cosine distribution turned by the matrix whose inverse is `inverse` and
/// whose determinant is `determinant`.
fn density(inverse: DMat3, determinant: f64, direction: DVec3) -> f64 {
    let original = inverse * direction;
    let length = original.length();
    let cosine = (original.z / length).max(0.0) / PI;
    // The solid angle around `direction` shrinks by `determinant · |M⁻¹ d|³` once turned back.
    cosine / (determinant * length * length * length)
}

/// A direction of the cosine distribution turned by `matrix`, from `random`, two numbers from 0 to 1.
fn sample_cosine(matrix: DMat3, random: DVec2) -> DVec3 {
    let cos_theta = random.x.sqrt();
    let sin_theta = (1.0 - random.x).sqrt();
    let phi = 2.0 * PI * random.y;
    (matrix * DVec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta)).normalize()
}

/// The point near `start` where `error` is the least, by Nelder and Mead's simplex search.
fn minimize(error: impl Fn([f64; 3]) -> f64, start: [f64; 3]) -> [f64; 3] {
    let mut simplex: [([f64; 3], f64); 4] = std::array::from_fn(|corner| {
        let mut point = start;
        if let Some(axis) = corner.checked_sub(1) {
            point[axis] += SEARCH_START_SIZE;
        }
        (point, error(point))
    });
    for _ in 0..SEARCH_STEPS {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (best, worst) = (simplex[0], simplex[3]);
        if (worst.1 - best.1).abs() < SEARCH_TOLERANCE * best.1.abs().max(MIN_SEARCH_ERROR) {
            break;
        }
        let mut center = [0.0; 3];
        for (point, _) in &simplex[..3] {
            for (sum, value) in center.iter_mut().zip(point) {
                *sum += value / 3.0;
            }
        }
        // The point at `t` along the line from the others' center (0) to the worst (1).
        let along = |t: f64| -> [f64; 3] {
            std::array::from_fn(|axis| center[axis] + t * (worst.0[axis] - center[axis]))
        };
        let reflected = along(-1.0);
        let reflected_error = error(reflected);
        if reflected_error < best.1 {
            let expanded = along(-2.0);
            let expanded_error = error(expanded);
            simplex[3] = if expanded_error < reflected_error {
                (expanded, expanded_error)
            } else {
                (reflected, reflected_error)
            };
        } else if reflected_error < simplex[2].1 {
            simplex[3] = (reflected, reflected_error);
        } else {
            let contracted = along(0.5);
            let contracted_error = error(contracted);
            if contracted_error < worst.1 {
                simplex[3] = (contracted, contracted_error);
            } else {
                for (point, point_error) in &mut simplex[1..] {
                    *point = std::array::from_fn(|axis| 0.5 * (best.0[axis] + point[axis]));
                    *point_error = error(*point);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex[0].0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_finds_a_bowl_s_bottom() {
        let bottom = [0.3, -0.2, 0.7];
        let found = minimize(
            |point| {
                point
                    .iter()
                    .zip(bottom)
                    .map(|(value, low)| (value - low) * (value - low))
                    .sum()
            },
            [0.0; 3],
        );
        for (value, low) in found.iter().zip(bottom) {
            assert!((value - low).abs() < 1e-3, "{found:?}");
        }
    }

    #[test]
    fn a_turned_cosine_s_density_integrates_to_one() {
        let lobe = CosineLobe {
            scale: DVec2::new(0.4, 0.7),
            skew: 0.3,
            frame: frame_around(DVec3::new(0.5, 0.0, 0.75_f64.sqrt())),
        };
        let matrix = lobe.matrix();
        let inverse = matrix.inverse();
        let determinant = matrix.determinant().abs();
        let steps = 300;
        let mut total = 0.0;
        for row in 0..steps {
            let cos_theta = 2.0 * (row as f64 + 0.5) / steps as f64 - 1.0;
            let sin_theta = (1.0 - cos_theta * cos_theta).sqrt();
            for column in 0..2 * steps {
                let phi = PI * (column as f64 + 0.5) / steps as f64;
                let direction = DVec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta);
                total += density(inverse, determinant, direction)
                    * (2.0 / steps as f64)
                    * (PI / steps as f64);
            }
        }
        assert!((total - 1.0).abs() < 1e-3, "{total}");
    }

    #[test]
    fn a_rough_view_along_the_normal_fits_a_round_lobe_of_the_brdf_s_albedo() {
        let (_, cell) = fit_cell(TABLE_SIZE - 1, 0, None);
        // Facing the view, the lobe is round and points along the normal: a diagonal matrix, X and Y alike.
        let inverse = cell.inverse;
        assert!((inverse.x_axis.x - inverse.y_axis.y).abs() < 1e-6 * inverse.y_axis.y.abs());
        assert!(inverse.z_axis.x.abs() < 1e-6 && inverse.x_axis.z.abs() < 1e-6);
        // A rough surface reflects most of the light, and the part Fresnel weighs is a small share of it.
        assert!(
            cell.magnitude > 0.3 && cell.magnitude <= 1.0,
            "{}",
            cell.magnitude
        );
        assert!(cell.fresnel > 0.0 && cell.fresnel < 0.1 * cell.magnitude);
    }
}
