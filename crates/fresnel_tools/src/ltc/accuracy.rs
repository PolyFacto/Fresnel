//! The committed tables (`crates/fresnel_render/src/ltc/`) against the exact light of a rectangle, read and used as
//! the lighting does (`area_light.wgsl` in `fresnel_render`): a change to the BRDF without fitting them again, or to
//! the fit, fails here.

use std::f64::consts::PI;

use fresnel_core::math::{DMat3, DVec2, DVec3};
use fresnel_jobs::JobSystem;

use super::brdf;
use super::half::from_f16_bits;
use super::table::TABLE_SIZE;

/// The tables as `fresnel_render` embeds them.
const MATRIX_BYTES: &[u8] = include_bytes!("../../../fresnel_render/src/ltc/matrix.bin");
const AMPLITUDE_BYTES: &[u8] = include_bytes!("../../../fresnel_render/src/ltc/amplitude.bin");

/// Values of a texel of each table.
const MATRIX_VALUES: usize = 4;
const AMPLITUDE_VALUES: usize = 2;

/// The tables' texels, as the GPU reads them.
struct Tables {
    matrix: Vec<f64>,
    amplitude: Vec<f64>,
}

impl Tables {
    fn embedded() -> Self {
        let decode = |bytes: &[u8]| -> Vec<f64> {
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f64::from(from_f16_bits(u16::from_le_bytes(*pair))))
                .collect()
        };
        Self {
            matrix: decode(MATRIX_BYTES),
            amplitude: decode(AMPLITUDE_BYTES),
        }
    }

    /// The `values` values of the texel at `column` and `row` of `table`, filtered between its neighbors as the GPU
    /// does at `at`, in texels from the first's center.
    fn filtered<const VALUES: usize>(table: &[f64], at: DVec2) -> [f64; VALUES] {
        let last = (TABLE_SIZE - 1) as f64;
        let at = at.clamp(DVec2::ZERO, DVec2::splat(last));
        let low = at.floor();
        let share = at - low;
        let mut values = [0.0; VALUES];
        for (row_offset, row_weight) in [(0.0, 1.0 - share.y), (1.0, share.y)] {
            for (column_offset, column_weight) in [(0.0, 1.0 - share.x), (1.0, share.x)] {
                let row = (low.y + row_offset).min(last) as usize;
                let column = (low.x + column_offset).min(last) as usize;
                let first = (row * TABLE_SIZE + column) * VALUES;
                for (value, texel) in values.iter_mut().zip(&table[first..first + VALUES]) {
                    *value += row_weight * column_weight * texel;
                }
            }
        }
        values
    }

    /// The inverse matrix and the magnitude of the reflection, Fresnel taken as 1, at `roughness`, `cos_view`
    /// (`area_light_tables` in `area_light.wgsl`).
    fn lookup(&self, roughness: f64, cos_view: f64) -> (DMat3, f64) {
        let roughness = roughness.max(brdf::MIN_ROUGHNESS);
        let at = DVec2::new((1.0 - cos_view).max(0.0).sqrt(), roughness) * (TABLE_SIZE - 1) as f64;
        let [a, b, c, d] = Self::filtered::<MATRIX_VALUES>(&self.matrix, at);
        let [magnitude, _] = Self::filtered::<AMPLITUDE_VALUES>(&self.amplitude, at);
        let inverse = DMat3::from_cols(DVec3::new(a, 0.0, c), DVec3::Y, DVec3::new(b, 0.0, d));
        (inverse, magnitude)
    }
}

/// The integral of the cosine over the arc from `a` to `b` around the shaded point, times 2π (`edge_integral`).
fn edge_integral(a: DVec3, b: DVec3) -> f64 {
    let normal = a.cross(b);
    let sine = normal.length();
    if sine <= 0.0 {
        return 0.0;
    }
    sine.atan2(a.dot(b)) * normal.z / sine
}

/// The share of a cosine lobe around +Z the quad of `corners` (from the shaded point) covers, clipped to the horizon
/// (`quad_form_factor`).
fn quad_form_factor(corners: [DVec3; 4]) -> f64 {
    let mut sum = 0.0;
    let mut exit = DVec3::ZERO;
    let mut entry = DVec3::ZERO;
    for (index, &a) in corners.iter().enumerate() {
        let b = corners[(index + 1) % corners.len()];
        let crossing = || a.lerp(b, a.z / (a.z - b.z));
        sum += match (a.z >= 0.0, b.z >= 0.0) {
            (true, true) => edge_integral(a, b),
            (false, false) => 0.0,
            (true, false) => {
                exit = crossing();
                edge_integral(a, exit)
            }
            (false, true) => {
                entry = crossing();
                edge_integral(entry, b)
            }
        };
    }
    (sum + edge_integral(exit, entry)).abs() / (2.0 * PI)
}

/// A rectangle lit on one side, of luminance 1.
struct Rectangle {
    center: DVec3,
    half_width: DVec3,
    half_height: DVec3,
}

impl Rectangle {
    fn corners(&self) -> [DVec3; 4] {
        let (center, width, height) = (self.center, self.half_width, self.half_height);
        [
            center - width - height,
            center + width - height,
            center + width + height,
            center - width + height,
        ]
    }

    /// Its lit side.
    fn normal(&self) -> DVec3 {
        self.half_width.cross(self.half_height).normalize()
    }

    /// The integral over its surface, seen from `at`, of `light(direction)`, a radiance's weight towards the
    /// direction from `at`, by the midpoint rule over `steps` × `steps` cells.
    fn integral(&self, at: DVec3, steps: usize, light: impl Fn(DVec3) -> f64) -> f64 {
        let cell_area =
            4.0 * self.half_width.length() * self.half_height.length() / (steps * steps) as f64;
        let origin = self.center - self.half_width - self.half_height;
        let mut total = 0.0;
        for row in 0..steps {
            for column in 0..steps {
                let point = origin
                    + self.half_width * (2.0 * (column as f64 + 0.5) / steps as f64)
                    + self.half_height * (2.0 * (row as f64 + 0.5) / steps as f64);
                let offset = point - at;
                let distance_squared = offset.length_squared();
                let direction = offset / distance_squared.sqrt();
                let emitted = -direction.dot(self.normal());
                if emitted > 0.0 {
                    total += light(direction) * emitted / distance_squared * cell_area;
                }
            }
        }
        total
    }
}

/// Samples of the exact integrals along each side of the rectangle.
const EXACT_STEPS: usize = 300;

/// The relative RMS error of the reflection of a 1 × 0.5 m panel 1 m above a floor of `roughness` seen from 30° up,
/// through the tables, against its exact integral, over the floor around the panel's mirror image (the prototype of
/// #181 behind ADR 0079).
fn reflection_error(tables: &Tables, jobs: &JobSystem, roughness: f64) -> f64 {
    let panel = Rectangle {
        center: DVec3::Z,
        half_width: DVec3::new(0.5, 0.0, 0.0),
        half_height: DVec3::new(0.0, -0.25, 0.0),
    };
    let elevation = 30_f64.to_radians();
    let to_view = DVec3::new(-elevation.cos(), 0.0, elevation.sin());
    let alpha = brdf::alpha(roughness);
    let (inverse, magnitude) = tables.lookup(roughness, to_view.z);
    // The frame of the tables: X towards the view, Z the normal.
    let to_frame = |offset: DVec3| DVec3::new(-offset.x, -offset.y, offset.z);
    let (columns, rows) = (30, 16);
    let points: Vec<DVec3> = (0..rows)
        .flat_map(|row| {
            (0..columns).map(move |column| {
                DVec3::new(
                    -4.0 + 3.0 * (column as f64 + 0.5) / columns as f64,
                    -1.0 + 2.0 * (row as f64 + 0.5) / rows as f64,
                    0.0,
                )
            })
        })
        .collect();
    let mut pairs = vec![(0.0, 0.0); points.len()];
    jobs.parallel_for_mut(&mut pairs, columns, |first, batch| {
        for (offset, pair) in batch.iter_mut().enumerate() {
            let at = points[first + offset];
            let exact = panel.integral(at, EXACT_STEPS, |to_light| {
                brdf::reflected(to_view, to_light, alpha)
            });
            let corners = panel
                .corners()
                .map(|corner| inverse * to_frame(corner - at));
            *pair = (exact, magnitude * quad_form_factor(corners));
        }
    });
    let squared_error: f64 = pairs
        .iter()
        .map(|(exact, fitted)| (fitted - exact).powi(2))
        .sum();
    let squared: f64 = pairs.iter().map(|(exact, _)| exact * exact).sum();
    (squared_error / squared).sqrt()
}

#[test]
fn the_tables_hold_every_texel() {
    let half_floats = TABLE_SIZE * TABLE_SIZE;
    let bytes = size_of::<u16>();
    assert_eq!(MATRIX_BYTES.len(), half_floats * MATRIX_VALUES * bytes);
    assert_eq!(
        AMPLITUDE_BYTES.len(),
        half_floats * AMPLITUDE_VALUES * bytes
    );
}

#[test]
fn the_tables_reflect_a_panel_as_the_exact_integral_does() {
    let tables = Tables::embedded();
    let jobs = JobSystem::new().expect("the test machine starts threads");
    // ADR 0079's prototype: 0.2 %, 3.2 % and 10.5 %.
    for (roughness, most) in [(0.1, 0.005), (0.35, 0.04), (0.6, 0.12)] {
        let error = reflection_error(&tables, &jobs, roughness);
        assert!(error < most, "roughness {roughness}: {error}");
    }
}

#[test]
fn the_diffuse_light_is_the_exact_form_factor_clipped_to_the_horizon() {
    // A window standing across the floor's plane, half below it: what lies below the horizon lights nothing.
    let window = Rectangle {
        center: DVec3::new(1.0, 0.0, 0.0),
        half_width: DVec3::new(0.0, -0.6, 0.0),
        half_height: DVec3::new(0.0, 0.0, 0.5),
    };
    assert!(window.normal().x < 0.0, "lit towards the points");
    for at in [
        DVec3::ZERO,
        DVec3::new(0.5, 0.3, 0.0),
        DVec3::new(-2.0, -1.0, 0.0),
    ] {
        let exact = window.integral(at, EXACT_STEPS, |to_light| to_light.z.max(0.0) / PI);
        let corners = window.corners().map(|corner| corner - at);
        let clipped = quad_form_factor(corners);
        assert!(
            (clipped / exact - 1.0).abs() < 1e-3,
            "{at}: {clipped} {exact}"
        );
    }
}
