//! Volumes demo (ADR 0080): a volume of each shape, a turned box, a cylinder and a sphere, each with its blend
//! margin, around a global volume; the camera's target goes round them, through each, and their weights at it show
//! on screen.
//!
//! Run with `cargo run -p fresnel_platform --example volumes --features dev,profiling`. Press F4 three times for
//! the volumes' debug view, which draws each shape (bright) and its margin (faint); F3 shows the profiling overlay,
//! which lists the weights too. The camera's target is the yellow circle; its round trip is the grey one.
//!
//! What to check: each weight is 1 while the target is inside its shape, falls smoothly to 0 across its margin
//! (no jump where the fade starts or ends), and is 0 beyond; the global volume weighs 1 all the time. Space pauses
//! the round trip.

use std::error::Error;
use std::f32::consts::{FRAC_PI_6, TAU};
use std::fmt::Write as _;

use fresnel_app::{App, AppSettings, FrameTime, Position};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Camera, ClearColor, Color, DebugLines, ScreenText, TextPlacement};
use fresnel_script::Tags;
use fresnel_volumes::{Volume, VolumeShape, VolumeWeights};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The radius of the camera target's round trip, in meters: the volumes stand on it.
const ROUND_TRIP_RADIUS_M: f32 = 6.0;
/// How fast the camera's target goes round, in meters per second: slow enough to read the weights change.
const SPEED_M_PER_S: f32 = 1.2;
/// The camera's zoom: meters of the world the window's height shows, the whole round trip and its margins.
const VIEW_HEIGHT_M: f32 = 22.0;

/// The radius of the circle marking the camera's target, in meters.
const TARGET_MARK_RADIUS_M: f32 = 0.25;
/// Characters of the bar showing a weight of 1.
const BAR_CHARS: f32 = 20.0;

/// Background: a dark blue grey, linear.
const BACKGROUND: Color = Color::new(0.008, 0.01, 0.016);
const TARGET_COLOR: Color = Color::new(1.0, 0.8, 0.0);
const ROUND_TRIP_COLOR: Color = Color::new(0.08, 0.08, 0.1);
/// The legend's color: light grey.
const TEXT_COLOR: Color = Color::new(0.85, 0.85, 0.85);
/// The legend's place: the window's bottom-right corner, clear of the profiling overlay (top-left) and of the
/// camera's target (the middle).
const LEGEND: TextPlacement = TextPlacement {
    anchor: Vec2::new(1.0, 1.0),
    margin: 4.0,
    size: 1,
};

/// The action pausing the round trip.
const PAUSE: ButtonAction = ButtonAction::new("demo.pause");

/// The demo's volumes: a name, a shape, a margin and where it stands on the round trip, as an angle.
const VOLUMES: [(&str, VolumeShape, f32, f32); 3] = [
    (
        "crypt",
        VolumeShape::Box {
            size_m: Vec3::new(3.0, 2.0, 2.0),
            heading: FRAC_PI_6,
        },
        1.5,
        0.0,
    ),
    (
        "well",
        VolumeShape::Cylinder {
            radius_m: 1.5,
            height_m: 3.0,
        },
        1.0,
        TAU / 3.0,
    ),
    (
        "clearing",
        VolumeShape::Sphere { radius_m: 2.0 },
        2.0,
        2.0 * TAU / 3.0,
    ),
];

/// Where the camera's target is on its round trip, as an angle, and whether it is paused.
#[derive(Default)]
struct RoundTrip {
    angle: f32,
    is_paused: bool,
}

impl Resource for RoundTrip {}

/// The point of the round trip at `angle`.
fn on_round_trip(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), angle.sin(), 0.0) * ROUND_TRIP_RADIUS_M
}

/// Moves the camera's target along its round trip, unless paused.
fn move_camera(
    time: Res<FrameTime>,
    actions: Res<Actions>,
    mut trip: ResMut<RoundTrip>,
    mut camera: ResMut<Camera>,
) {
    if actions.just_pressed(PAUSE) {
        trip.is_paused = !trip.is_paused;
    }
    if !trip.is_paused {
        trip.angle = (trip.angle + SPEED_M_PER_S * time.frame_secs() / ROUND_TRIP_RADIUS_M) % TAU;
    }
    camera.target = on_round_trip(trip.angle);
}

/// Marks the camera's target and its round trip.
fn draw(camera: Res<Camera>, mut lines: ResMut<DebugLines>) {
    lines.clear();
    let ground = [Vec3::X, Vec3::Y];
    lines.push_circle(Vec3::ZERO, ground, ROUND_TRIP_RADIUS_M, ROUND_TRIP_COLOR);
    lines.push_circle(camera.target, ground, TARGET_MARK_RADIUS_M, TARGET_COLOR);
}

/// Writes each volume's weight at the camera's target, as a number and a bar, as of the last frame drawn.
fn write_legend(
    volumes: Query<(Entity, &Volume, &Tags)>,
    weights: Res<VolumeWeights>,
    trip: Res<RoundTrip>,
    mut legend: ResMut<Legend>,
    mut text: ResMut<ScreenText>,
) {
    let legend = &mut legend.0;
    legend.clear();
    let mut rows: Vec<_> = volumes.iter().collect();
    rows.sort_unstable_by_key(|(entity, ..)| *entity);
    for (entity, volume, tags) in rows {
        let weight = weights.weight(entity);
        let name = tags.0.first().map_or("", String::as_str);
        let _ = write!(legend, "{name:<9}{:<11}{weight:.3} ", volume.shape.name());
        // Every line as long, so that the columns stay aligned on the right.
        let filled = (weight * BAR_CHARS).round() as usize;
        for index in 0..BAR_CHARS as usize {
            legend.push(if index < filled { '#' } else { '.' });
        }
        legend.push('\n');
    }
    legend.push_str(if trip.is_paused {
        "paused, Space to go on"
    } else {
        "Space to pause"
    });
    text.clear();
    text.write(&*legend, LEGEND, TEXT_COLOR);
}

/// The legend's text, kept from frame to frame.
#[derive(Default)]
struct Legend(String);

impl Resource for Legend {}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let world = app.world_mut();
    world.insert_resource(Camera {
        view_height: VIEW_HEIGHT_M,
        ..Camera::default()
    });
    world.insert_resource(ClearColor(BACKGROUND));
    world.insert_resource(DebugLines::new());
    world.insert_resource(ScreenText::new());
    world.insert_resource(RoundTrip::default());
    world.insert_resource(Legend::default());
    world.spawn((
        Volume::new(VolumeShape::Everywhere),
        Tags(vec!["look".to_owned()]),
    ));
    for (name, shape, margin_m, angle) in VOLUMES {
        world.spawn((
            Position::new(on_round_trip(angle)),
            Volume {
                margin_m,
                priority: 1,
                ..Volume::new(shape)
            },
            Tags(vec![name.to_owned()]),
        ));
    }
    let mut bindings = Bindings::new();
    bindings.bind_button(PAUSE, ButtonInput::Key(KeyCode::Space));
    fresnel_input::add_actions(&mut app, bindings);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.volumes");
    schedule.add_system(world, stage, "demo.move_camera", move_camera);
    schedule.add_system(world, stage, "demo.draw", draw);
    schedule.add_system(world, stage, "demo.legend", write_legend);
    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel volumes demo"))?;
    Ok(())
}
