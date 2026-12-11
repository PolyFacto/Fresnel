//! Camera demo: a ground grid, the world's axes and a one-meter cube, seen through the orthographic camera under
//! each preset angle in turn, with a yellow cross on the point of the world under the cursor.
//!
//! Every few seconds the demo switches to the next angle of [`ANGLES`] and logs it. The point under the cursor
//! is logged as it moves: the ground's (Z = 0), or, in side view where the ground is seen edge-on, the point of
//! the vertical plane through the camera's target.
//!
//! Run with `cargo run -p fresnel_platform --example camera`. Axes: X red, Y green, Z blue, 3 m long; the grid
//! spans 20 m, with a brighter line every 5 m.
//!
//! Try: moving the cursor over the window, under every angle (the cross must stay exactly under the cursor),
//! resizing the window to any shape, Alt+Enter (borderless fullscreen and back). The whole grid stays visible
//! whatever the window's shape: narrow windows show more above and below, wide ones more on the sides.

use std::error::Error;

use fresnel_app::{App, AppSettings, FrameTime};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings};
use fresnel_jobs::JobSystem;
use fresnel_platform::{WindowSettings, WindowState};
use fresnel_render::{Camera, CameraAngle, CameraView, ClearColor, Color, DebugLines};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// Seconds of real time spent under each angle of [`ANGLES`].
const ANGLE_INTERVAL_SECS: f32 = 8.0;
/// Shortest move of the point under the cursor that is logged, in meters.
const AIM_REPORT_DISTANCE: f32 = 0.1;
/// Shortest time between two logs of the point under the cursor, in seconds: a few lines per second at most.
const AIM_REPORT_INTERVAL_SECS: f32 = 0.25;

/// The angles the demo goes through, in turn, with their names.
const ANGLES: [(&str, CameraAngle); 4] = [
    ("2:1 dimetric", CameraAngle::DIMETRIC),
    ("true isometric", CameraAngle::ISOMETRIC),
    ("top-down", CameraAngle::TOP_DOWN),
    ("side", CameraAngle::SIDE),
];

/// Meters from the origin to the edges of the grid.
const GRID_HALF_SIZE: i32 = 10;
/// Grid lines between two brighter ones.
const GRID_MAJOR_EVERY: i32 = 5;
/// Length of the drawn axes, in meters.
const AXIS_LENGTH: f32 = 3.0;
/// Corner of the cube nearest the origin, in meters; the cube is one meter wide.
const CUBE_CORNER: Vec3 = Vec3::new(3.0, 2.0, 0.0);
/// Half the length of the cross on the point under the cursor, in meters.
const CROSS_HALF_SIZE: f32 = 0.3;

/// Background: a dark blue grey, linear.
const BACKGROUND: Color = Color::new(0.008, 0.01, 0.016);
const GRID_MINOR: Color = Color::new(0.04, 0.04, 0.05);
const GRID_MAJOR: Color = Color::new(0.15, 0.15, 0.18);
const AXIS_X: Color = Color::new(0.9, 0.05, 0.05);
const AXIS_Y: Color = Color::new(0.05, 0.8, 0.05);
const AXIS_Z: Color = Color::new(0.1, 0.2, 1.0);
const CUBE: Color = Color::new(0.7, 0.7, 0.7);
const CROSS: Color = Color::new(1.0, 0.8, 0.0);

/// Seconds of real time spent under the current angle, and which one it is.
#[derive(Default)]
struct AngleClock {
    secs: f32,
    angle: usize,
}
impl Resource for AngleClock {}

/// The last point under the cursor that was logged, and the seconds since.
#[derive(Default)]
struct AimReport {
    last: Option<Vec3>,
    secs: f32,
}
impl Resource for AimReport {}

/// Switches to the next angle when its time is up.
fn cycle_angle(time: Res<FrameTime>, mut clock: ResMut<AngleClock>, mut camera: ResMut<Camera>) {
    clock.secs += time.frame_secs();
    if clock.secs < ANGLE_INTERVAL_SECS {
        return;
    }
    clock.secs = 0.0;
    clock.angle = (clock.angle + 1) % ANGLES.len();
    let (name, angle) = ANGLES[clock.angle];
    camera.angle = angle;
    info!("angle: {name}");
}

/// Draws the grid, the axes, the cube, and the cross on the point under the cursor; logs that point when it
/// moves.
fn draw(
    time: Res<FrameTime>,
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    mut lines: ResMut<DebugLines>,
    mut report: ResMut<AimReport>,
) {
    lines.clear();
    push_grid(&mut lines);
    push_axes(&mut lines);
    push_cube(&mut lines);
    let view = camera.view(UVec2::new(window.width(), window.height()));
    let aimed = actions
        .cursor()
        .and_then(|cursor| aimed_point(&camera, &view, cursor));
    if let Some(point) = aimed {
        push_cross(&mut lines, point);
    }
    report.secs += time.frame_secs();
    let has_moved = match (aimed, report.last) {
        (Some(point), Some(last)) => point.distance(last) >= AIM_REPORT_DISTANCE,
        (aimed, last) => aimed.is_some() != last.is_some(),
    };
    if has_moved && report.secs >= AIM_REPORT_INTERVAL_SECS {
        match aimed {
            Some(point) => info!(
                "under the cursor: ({:.2}, {:.2}, {:.2}) m",
                point.x, point.y, point.z
            ),
            None => info!("under the cursor: nothing"),
        }
        report.last = aimed;
        report.secs = 0.0;
    }
}

/// The point of the world under `cursor`: the ground's, or the point of the plane facing the camera through
/// its target when the ground is seen edge-on.
fn aimed_point(camera: &Camera, view: &CameraView, cursor: Vec2) -> Option<Vec3> {
    view.ground_point(cursor).or_else(|| {
        let ray = view.screen_ray(cursor);
        ray.intersect_plane(camera.target, ray.direction())
    })
}

fn push_grid(lines: &mut DebugLines) {
    let extent = GRID_HALF_SIZE as f32;
    for step in -GRID_HALF_SIZE..=GRID_HALF_SIZE {
        let color = if step % GRID_MAJOR_EVERY == 0 {
            GRID_MAJOR
        } else {
            GRID_MINOR
        };
        let offset = step as f32;
        lines.push(
            Vec3::new(offset, -extent, 0.0),
            Vec3::new(offset, extent, 0.0),
            color,
        );
        lines.push(
            Vec3::new(-extent, offset, 0.0),
            Vec3::new(extent, offset, 0.0),
            color,
        );
    }
}

fn push_axes(lines: &mut DebugLines) {
    for (axis, color) in [(Vec3::X, AXIS_X), (Vec3::Y, AXIS_Y), (Vec3::Z, AXIS_Z)] {
        lines.push(Vec3::ZERO, axis * AXIS_LENGTH, color);
    }
}

/// The twelve edges of the one-meter cube at [`CUBE_CORNER`].
fn push_cube(lines: &mut DebugLines) {
    let corner = |x: f32, y: f32, z: f32| CUBE_CORNER + Vec3::new(x, y, z);
    let square = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    for (index, &(x, y)) in square.iter().enumerate() {
        let (next_x, next_y) = square[(index + 1) % square.len()];
        lines.push(corner(x, y, 0.0), corner(next_x, next_y, 0.0), CUBE);
        lines.push(corner(x, y, 1.0), corner(next_x, next_y, 1.0), CUBE);
        lines.push(corner(x, y, 0.0), corner(x, y, 1.0), CUBE);
    }
}

/// A cross along the three axes, seen from every angle.
fn push_cross(lines: &mut DebugLines, center: Vec3) {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        let arm = axis * CROSS_HALF_SIZE;
        lines.push(center - arm, center + arm, CROSS);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let (name, angle) = ANGLES[0];
    app.world_mut().insert_resource(Camera {
        angle,
        ..Camera::default()
    });
    app.world_mut().insert_resource(ClearColor(BACKGROUND));
    app.world_mut().insert_resource(DebugLines::new());
    app.world_mut().insert_resource(AngleClock::default());
    app.world_mut().insert_resource(AimReport::default());
    // No action: the actions hold where the cursor is.
    fresnel_input::add_actions(&mut app, Bindings::new());
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.camera");
    schedule.add_system(world, stage, "demo.cycle_angle", cycle_angle);
    let stage = schedule.add_stage("demo.draw");
    schedule.add_system(world, stage, "demo.draw", draw);

    info!("angle: {name}");
    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel camera demo"))?;
    Ok(())
}
