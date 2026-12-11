//! The tests' own ball and surfaces, in `tests/ball/content/physics`, as a game's content holds them: what the
//! ball's tests and benchmarks roll it with.

use fresnel_assets::{Asset, Surfaces};
use fresnel_physics::BallSettings;

const BALL_FILE: &[u8] = include_bytes!("content/physics/ball.ron");
const SURFACES_FILE: &[u8] = include_bytes!("content/physics/surfaces.ron");

/// A tick of the simulation at its default rate, 60 per second.
pub const TICK_SECS: f32 = 1.0 / 60.0;

/// The tests' ball.
pub fn settings() -> BallSettings {
    BallSettings::decode(BALL_FILE).expect("the tests' ball is valid")
}

/// The tests' surfaces.
pub fn surfaces() -> Surfaces {
    Surfaces::decode(SURFACES_FILE).expect("the tests' surfaces are valid")
}
