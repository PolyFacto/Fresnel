//! The shadows demo's sky: the sun by day, the moon by night, with the ambient light and the exposure of each,
//! and keys to switch between them and to move the sun.

use std::f32::consts::{FRAC_PI_2, TAU};

use fresnel_core::info;
use fresnel_ecs::{Component, Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{AmbientLight, Color, DirectionalLight, PostProcess};
use fresnel_volumes::{Volume, VolumeShape};

/// Degrees the left and right arrows turn the sun by.
const HEADING_STEP_DEG: f32 = 15.0;
/// Degrees the up and down arrows raise or lower the sun by.
const ELEVATION_STEP_DEG: f32 = 5.0;
/// The lowest and highest the sun goes, in degrees: never on the horizon nor straight above, where shadows
/// would be endless or vanish.
const ELEVATION_RANGE_DEG: (f32, f32) = (5.0, 85.0);

const NEXT_MOOD: ButtonAction = ButtonAction::new("demo.next_mood");
const TURN_LEFT: ButtonAction = ButtonAction::new("demo.sun_left");
const TURN_RIGHT: ButtonAction = ButtonAction::new("demo.sun_right");
const RAISE: ButtonAction = ButtonAction::new("demo.sun_up");
const LOWER: ButtonAction = ButtonAction::new("demo.sun_down");

/// The time of day the bench is lit at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    /// A bright sun and a dimmer sky: the sun's shadows, the fires' light vanishing.
    #[default]
    Day,
    /// A faint moon: the brazier's fire and the lamp light the bench, and cast its shadows.
    Night,
}

impl Mood {
    fn next(self) -> Self {
        match self {
            Self::Day => Self::Night,
            Self::Night => Self::Day,
        }
    }

    /// The sun's or moon's color and illuminance (lux), the ambient light, and the exposure (EV100).
    fn lights(self) -> (Color, f32, AmbientLight, f32) {
        match self {
            Self::Day => (
                Color::new(1.0, 0.95, 0.9),
                60_000.0,
                AmbientLight {
                    sky: Color::new(0.5, 0.65, 1.0),
                    ground: Color::new(0.4, 0.35, 0.3),
                    illuminance_lux: 8_000.0,
                },
                14.0,
            ),
            Self::Night => (
                Color::new(0.6, 0.7, 1.0),
                1.0,
                AmbientLight {
                    sky: Color::new(0.3, 0.4, 0.7),
                    ground: Color::new(0.2, 0.2, 0.2),
                    illuminance_lux: 1.0,
                },
                1.5,
            ),
        }
    }
}

/// Where the sun stands, in degrees, as [`DirectionalLight`] measures it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunPlace {
    pub heading_deg: f32,
    pub elevation_deg: f32,
}

/// The time of day, kept by the demo.
pub struct Sky {
    mood: Mood,
}
impl Resource for Sky {}

/// The entity holding the sun and the ambient light.
pub struct Heavens;
impl Component for Heavens {}

/// Binds the keys: L for the other time of day, the left and right arrows to turn the sun, the up and down
/// arrows to raise or lower it.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(NEXT_MOOD, ButtonInput::Key(KeyCode::KeyL));
    bindings.bind_button(TURN_LEFT, ButtonInput::Key(KeyCode::ArrowLeft));
    bindings.bind_button(TURN_RIGHT, ButtonInput::Key(KeyCode::ArrowRight));
    bindings.bind_button(RAISE, ButtonInput::Key(KeyCode::ArrowUp));
    bindings.bind_button(LOWER, ButtonInput::Key(KeyCode::ArrowDown));
}

/// Spawns the sun at `place` and the ambient light of `mood`, and sets its exposure.
pub fn spawn(world: &mut World, mood: Mood, place: SunPlace) {
    let (color, illuminance_lux, ambient, ev100) = mood.lights();
    let sun = DirectionalLight {
        color,
        illuminance_lux,
        heading: place.heading_deg.to_radians(),
        elevation: place.elevation_deg.to_radians(),
    };
    world.spawn((Heavens, sun, ambient));
    // The exposure follows the time of day: the heavens bring it, a global volume.
    world.spawn((
        Heavens,
        Volume::new(VolumeShape::Everywhere),
        PostProcess::with_exposure(ev100),
    ));
    world.insert_resource(Sky { mood });
    info!(
        "sky: {mood:?}, {}; L for the other time of day, the arrows to move the sun",
        describe(&sun)
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut sky: ResMut<Sky>,
    mut heavens: Query<(&Heavens, &mut DirectionalLight, &mut AmbientLight)>,
    mut looks: Query<(&Heavens, &mut PostProcess)>,
) {
    let is_mood_changed = actions.just_pressed(NEXT_MOOD);
    if is_mood_changed {
        sky.mood = sky.mood.next();
    }
    let turn = step(&actions, TURN_RIGHT, TURN_LEFT) * HEADING_STEP_DEG.to_radians();
    let rise = step(&actions, RAISE, LOWER) * ELEVATION_STEP_DEG.to_radians();
    if !is_mood_changed && turn == 0.0 && rise == 0.0 {
        return;
    }
    let (color, illuminance_lux, ambient, ev100) = sky.mood.lights();
    let (lowest, highest) = ELEVATION_RANGE_DEG;
    for (_, sun, ambient_light) in heavens.iter_mut() {
        *sun = DirectionalLight {
            color,
            illuminance_lux,
            heading: (sun.heading + turn).rem_euclid(TAU),
            elevation: (sun.elevation + rise)
                .clamp(lowest.to_radians(), highest.to_radians().min(FRAC_PI_2)),
        };
        *ambient_light = ambient;
        info!("sky: {:?}, {}", sky.mood, describe(sun));
    }
    for (_, look) in looks.iter_mut() {
        look.exposure_ev100 = Some(ev100);
    }
}

/// 1 when `more` was just pressed, −1 when `less` was, 0 otherwise.
fn step(actions: &Actions, more: ButtonAction, less: ButtonAction) -> f32 {
    f32::from(i8::from(actions.just_pressed(more)) - i8::from(actions.just_pressed(less)))
}

/// Where `sun` stands, as the log shows it.
fn describe(sun: &DirectionalLight) -> String {
    format!(
        "sun heading {:.0}°, {:.0}° high",
        sun.heading.to_degrees(),
        sun.elevation.to_degrees()
    )
}
