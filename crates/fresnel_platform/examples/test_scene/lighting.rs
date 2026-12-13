//! The test scene's lights, besides the braziers' (`hall.rs`): a sun or moon turning around the hall, the sky's
//! and ground's ambient light, and a light following the cursor; keys to change the time of day, the exposure, the
//! tonemapper and the bloom.

use std::f32::consts::TAU;

use fresnel_app::{FrameTime, Position};
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec3};
use fresnel_ecs::{Component, Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::WindowState;
use fresnel_render::{
    AmbientLight, Bloom, BloomResolution, Camera, Color, DirectionalLight, PointLight, PostProcess,
    RenderQuality, Tonemapping,
};
use fresnel_volumes::{Volume, VolumeShape};

/// Seconds the sun takes to go once around the hall.
const SUN_TURN_SECS: f32 = 40.0;
/// Steps of the exposure keys, in exposure values.
const EXPOSURE_STEP_EV: f32 = 0.5;
/// The bloom's intensities the bloom key goes through, then off.
const BLOOM_INTENSITIES: [f32; 4] = [0.02, 0.04, 0.08, 0.16];

/// The light following the cursor: a bare bulb of 100 W, warm white, held above the ground.
const CURSOR_LIGHT: PointLight =
    PointLight::new(Color::new(1.0, 0.85, 0.7), 1_500.0, 8.0).with_shadows();
/// Meters above the ground under the cursor the cursor's light is held.
const CURSOR_LIGHT_HEIGHT_M: f32 = 1.2;

const NEXT_MOOD: ButtonAction = ButtonAction::new("demo.next_mood");
const BRIGHTER: ButtonAction = ButtonAction::new("demo.brighter");
const DARKER: ButtonAction = ButtonAction::new("demo.darker");
const NEXT_TONEMAPPING: ButtonAction = ButtonAction::new("demo.next_tonemapping");
const NEXT_BLOOM: ButtonAction = ButtonAction::new("demo.next_bloom");
const NEXT_BLOOM_RESOLUTION: ButtonAction = ButtonAction::new("demo.next_bloom_resolution");

/// The time of day the hall is lit at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mood {
    /// A low sun, blue sky: the sun and the fires about as bright.
    #[default]
    Dusk,
    /// A bright moon, a dark sky: the fires light the hall.
    Night,
    /// A high sun, a bright sky: the fires' glow, set for the dark, vanishes in daylight.
    Day,
}

/// What a [`Mood`] lights the hall with, and the exposure it is seen at.
struct MoodLights {
    sun: DirectionalLight,
    ambient: AmbientLight,
    ev100: f32,
}

impl Mood {
    fn next(self) -> Self {
        match self {
            Self::Dusk => Self::Night,
            Self::Night => Self::Day,
            Self::Day => Self::Dusk,
        }
    }

    fn lights(self) -> MoodLights {
        let sun = |color, illuminance_lux, elevation_deg: f32| DirectionalLight {
            color,
            illuminance_lux,
            elevation: elevation_deg.to_radians(),
            ..DirectionalLight::default()
        };
        let ambient = |sky, ground, illuminance_lux| AmbientLight {
            sky,
            ground,
            illuminance_lux,
        };
        match self {
            Self::Dusk => MoodLights {
                sun: sun(Color::new(1.0, 0.7, 0.45), 60.0, 25.0),
                ambient: ambient(
                    Color::new(0.45, 0.55, 0.85),
                    Color::new(0.35, 0.3, 0.25),
                    3.0,
                ),
                ev100: 2.5,
            },
            Self::Night => MoodLights {
                sun: sun(Color::new(0.6, 0.7, 1.0), 1.0, 50.0),
                ambient: ambient(Color::new(0.3, 0.4, 0.7), Color::new(0.2, 0.2, 0.2), 1.5),
                ev100: 1.5,
            },
            Self::Day => MoodLights {
                sun: sun(Color::new(1.0, 0.95, 0.9), 60_000.0, 50.0),
                ambient: ambient(
                    Color::new(0.5, 0.65, 1.0),
                    Color::new(0.4, 0.35, 0.3),
                    12_000.0,
                ),
                ev100: 14.0,
            },
        }
    }
}

/// The time of day, kept by the demo.
#[derive(Default)]
pub struct Lighting {
    mood: Mood,
}
impl Resource for Lighting {}

/// The entity holding the sun and the ambient light.
pub struct Sky;
impl Component for Sky {}

/// The light following the cursor.
pub struct CursorLight;
impl Component for CursorLight {}

/// The demo's keys, besides the runner's: L for the next time of day, the up and down arrows for the exposure, T for
/// the other tonemapper, B for the next bloom intensity, R for the other bloom resolution.
pub fn bindings() -> Bindings {
    let mut bindings = Bindings::new();
    bindings.bind_button(NEXT_MOOD, ButtonInput::Key(KeyCode::KeyL));
    bindings.bind_button(BRIGHTER, ButtonInput::Key(KeyCode::ArrowUp));
    bindings.bind_button(DARKER, ButtonInput::Key(KeyCode::ArrowDown));
    bindings.bind_button(NEXT_TONEMAPPING, ButtonInput::Key(KeyCode::KeyT));
    bindings.bind_button(NEXT_BLOOM, ButtonInput::Key(KeyCode::KeyB));
    bindings.bind_button(NEXT_BLOOM_RESOLUTION, ButtonInput::Key(KeyCode::KeyR));
    bindings
}

/// Spawns the sky and the cursor's light, and sets the exposure of the first time of day, the default tonemapper
/// and the default bloom.
pub fn spawn(world: &mut World) {
    let mood = Mood::default();
    let lights = mood.lights();
    world.spawn((Sky, lights.sun, lights.ambient));
    world.spawn((
        CursorLight,
        Position::new(Vec3::Z * CURSOR_LIGHT_HEIGHT_M),
        CURSOR_LIGHT,
    ));
    // The exposure and the bloom's intensity: a global volume the keys change.
    world.spawn((
        Volume::new(VolumeShape::Everywhere),
        PostProcess {
            bloom_intensity: Some(Bloom::DEFAULT_INTENSITY),
            ..PostProcess::with_exposure(lights.ev100)
        },
    ));
    world.insert_resource(Tonemapping::default());
    world.insert_resource(Bloom::default());
    world.insert_resource(Lighting { mood });
    let quality = RenderQuality::default();
    info!(
        "lighting: {mood:?} at {} EV, {:?}, bloom {}; L for the next time of day, up and down arrows for the \
         exposure, T for the other tonemapper, B for the next bloom intensity, R for the other bloom resolution",
        lights.ev100,
        Tonemapping::default(),
        describe_bloom(Bloom::DEFAULT_INTENSITY, &quality)
    );
}

/// Applies the keys pressed since the previous frame (presentation): the time of day, the exposure.
pub fn control(
    actions: Res<Actions>,
    mut lighting: ResMut<Lighting>,
    mut skies: Query<(&Sky, &mut DirectionalLight, &mut AmbientLight)>,
    mut looks: Query<&mut PostProcess>,
) {
    let Some(look) = looks.iter_mut().next() else {
        return;
    };
    let ev100 = look.exposure_ev100.get_or_insert_default();
    if actions.just_pressed(NEXT_MOOD) {
        lighting.mood = lighting.mood.next();
        let lights = lighting.mood.lights();
        for (_, sun, ambient) in skies.iter_mut() {
            *sun = DirectionalLight {
                heading: sun.heading,
                ..lights.sun
            };
            *ambient = lights.ambient;
        }
        *ev100 = lights.ev100;
        info!("lighting: {:?} at {} EV", lighting.mood, *ev100);
    }
    let step = match (actions.just_pressed(BRIGHTER), actions.just_pressed(DARKER)) {
        (true, false) => -EXPOSURE_STEP_EV,
        (false, true) => EXPOSURE_STEP_EV,
        _ => return,
    };
    *ev100 += step;
    info!("exposure: {} EV", *ev100);
}

/// Switches to the other tonemapper when T is pressed (presentation).
pub fn switch_tonemapping(actions: Res<Actions>, mut tonemapping: ResMut<Tonemapping>) {
    if !actions.just_pressed(NEXT_TONEMAPPING) {
        return;
    }
    *tonemapping = match *tonemapping {
        Tonemapping::AgX => Tonemapping::AcesFilmic,
        Tonemapping::AcesFilmic => Tonemapping::AgX,
    };
    info!("tonemapping: {:?}", *tonemapping);
}

/// Goes to the next bloom intensity when B is pressed, off after the strongest (the quality's bloom), and to the
/// other bloom resolution when R is (presentation).
pub fn switch_bloom(
    actions: Res<Actions>,
    mut looks: Query<&mut PostProcess>,
    mut quality: ResMut<RenderQuality>,
) {
    let Some(look) = looks.iter_mut().next() else {
        return;
    };
    let bloom = look.bloom_intensity.get_or_insert(Bloom::DEFAULT_INTENSITY);
    if actions.just_pressed(NEXT_BLOOM) {
        let stronger = BLOOM_INTENSITIES
            .into_iter()
            .find(|intensity| quality.bloom.is_none() || *intensity > *bloom);
        match stronger {
            Some(intensity) => {
                *bloom = intensity;
                quality.bloom = Some(quality.bloom.unwrap_or_default());
            }
            None => quality.bloom = None,
        }
    } else if actions.just_pressed(NEXT_BLOOM_RESOLUTION) {
        quality.bloom = quality.bloom.map(|resolution| match resolution {
            BloomResolution::Half => BloomResolution::Quarter,
            BloomResolution::Quarter => BloomResolution::Half,
        });
    } else {
        return;
    }
    info!("bloom: {}", describe_bloom(*bloom, &quality));
}

/// How a bloom of `intensity` at `quality` shows in the log.
fn describe_bloom(intensity: f32, quality: &RenderQuality) -> String {
    match quality.bloom {
        Some(resolution) => format!("{intensity} at {resolution:?} resolution"),
        None => "off".to_owned(),
    }
}

/// Turns the sun around the hall (presentation).
pub fn turn_sun(time: Res<FrameTime>, mut suns: Query<(&Sky, &mut DirectionalLight)>) {
    let turn = TAU * time.frame_secs() / SUN_TURN_SECS;
    for (_, sun) in suns.iter_mut() {
        sun.heading = (sun.heading + turn).rem_euclid(TAU);
    }
}

/// Holds the cursor's light above the ground under the cursor (presentation); it stays where it was while the
/// cursor is out of the window.
pub fn follow_cursor(
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    mut lights: Query<(&CursorLight, &mut Position)>,
) {
    let view = camera.view(UVec2::new(window.width(), window.height()));
    let Some(ground) = actions
        .cursor()
        .and_then(|cursor| view.ground_point(cursor))
    else {
        return;
    };
    for (_, position) in lights.iter_mut() {
        position.teleport(ground + Vec3::Z * CURSOR_LIGHT_HEIGHT_M);
    }
}
