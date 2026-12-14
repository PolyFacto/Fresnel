//! The ball against the figures physics gives (ADR 0056): it stops on flat felt after the distance its friction
//! and rolling resistance give, keeps its speed on ice, bounces off a border at the angle its restitution gives,
//! skids then rolls at 5/7 of its speed, rests where a slope holds it; it drops into the cup when slow and runs
//! over it when fast, never goes through a rail, and stops at the same point, bit for bit, on every machine.

mod content;
#[path = "../static_world/kit.rs"]
mod kit;
mod system;
mod world;

use content::TICK_SECS;
use fresnel_core::math::Vec3;
use fresnel_physics::{Ball, BallEvent, BallTuning, StaticWorld};
use kit::{BALL_RADIUS_M, FELT_M, Kit, Piece};
use world::{Slope, flat, gravity, railed, tuning, tuning_with_substeps, values, walled};

/// Seconds a ball is given to come to rest before a test fails.
const MAX_ROLL_SECS: f32 = 60.0;
/// Precision of figures that the ball's motion should give exactly, but for rounding.
const ROUNDING: f32 = 1e-5;

/// Precision of a rolling ball's energy against physics: the error of the substeps over the tests' descents,
/// 1.2 % at most, with one substep per tick.
const ENERGY_PRECISION: f32 = 0.02;
/// Least share of the distance its speed gives that a ball covers in a tick, on the test hole: its path bends
/// over the hump and the kicker. A substep lost out of the tests' four would leave three quarters.
const LEAST_MOVE_SHARE: f32 = 0.97;

/// A ball rolled until it rests: where, and what happened to it.
struct Rolled {
    center: Vec3,
    ball: Ball,
    events: Vec<BallEvent>,
    ticks: u32,
}

/// Rolls `ball`, centered on `center`, tick by tick until it comes to rest.
fn roll_to_rest(
    world: &StaticWorld,
    tuning: &BallTuning,
    mut ball: Ball,
    mut center: Vec3,
) -> Rolled {
    let mut events = Vec::new();
    let mut ticks = 0;
    while !ball.is_at_rest() {
        assert!(
            ticks as f32 * TICK_SECS < MAX_ROLL_SECS,
            "the ball never comes to rest, at {center} moving at {}",
            ball.velocity()
        );
        ball.advance(&mut center, world, tuning, TICK_SECS, &mut |event| {
            events.push(event);
        });
        ticks += 1;
    }
    Rolled {
        center,
        ball,
        events,
        ticks,
    }
}

/// A ball resting on a flat floor at height `floor_m`, at `(x, y)`, shot with `velocity`.
fn shot_from(x: f32, y: f32, floor_m: f32, velocity: Vec3) -> (Ball, Vec3) {
    let mut ball = Ball::new();
    ball.shoot(velocity);
    (ball, Vec3::new(x, y, floor_m + BALL_RADIUS_M))
}

#[test]
fn a_ball_on_flat_felt_stops_after_the_distance_its_surface_gives() {
    let world = flat("felt");
    let tuning = tuning(&world);
    let felt = values("felt");
    let speed = 2.0;
    let (ball, start) = shot_from(0.0, 0.0, 0.0, Vec3::new(speed, 0.0, 0.0));
    let rolled = roll_to_rest(&world, &tuning, ball, start);

    // It skids until it rolls at 5/7 of its speed, braked by its sliding friction, then rolls to a stop, slowed
    // by 5/7 of its rolling resistance.
    let rolling = speed * 5.0 / 7.0;
    let skid_m = (speed * speed - rolling * rolling) / (2.0 * felt.sliding_friction * gravity());
    let roll_m = rolling * rolling / (2.0 * 5.0 / 7.0 * felt.rolling_resistance * gravity());
    let expected = skid_m + roll_m;
    let travelled = rolled.center.x - start.x;
    assert!(
        (travelled - expected).abs() < expected * 0.01,
        "{travelled} m instead of {expected} m"
    );
    assert_eq!(rolled.center.y, start.y);
    assert!((rolled.center.z - start.z).abs() < ROUNDING);
    assert_eq!(rolled.events, [BallEvent::Shot, BallEvent::Rest]);
}

#[test]
fn a_hard_shot_skids_then_rolls_at_five_sevenths_of_its_speed() {
    let world = flat("felt");
    let tuning = tuning(&world);
    let felt = values("felt");
    let speed = 3.5;
    let (mut ball, mut center) = shot_from(0.0, 0.0, 0.0, Vec3::new(speed, 0.0, 0.0));
    let skid_secs = 2.0 * speed / (7.0 * felt.sliding_friction * gravity());
    let mut secs = 0.0;
    while slip(&ball) > ROUNDING {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
        secs += TICK_SECS;
    }
    assert!(
        (secs - skid_secs).abs() <= TICK_SECS,
        "rolls after {secs} s instead of {skid_secs} s"
    );
    // Rolling since less than a tick, slowed by its rolling resistance only since.
    let rolling = speed * 5.0 / 7.0;
    let slowing = 5.0 / 7.0 * felt.rolling_resistance * gravity() * TICK_SECS;
    let rolls_at = ball.velocity().x;
    assert!(
        rolls_at <= rolling && rolls_at >= rolling - slowing - ROUNDING,
        "rolls at {rolls_at} m/s instead of {rolling} m/s"
    );
}

/// The speed of the point of `ball` touching a flat floor: its skid.
fn slip(ball: &Ball) -> f32 {
    (ball.velocity()
        + ball
            .angular_velocity()
            .cross(Vec3::new(0.0, 0.0, -BALL_RADIUS_M)))
    .length()
}

#[test]
fn a_ball_on_ice_keeps_its_speed() {
    let world = flat("ice");
    let tuning = tuning(&world);
    let velocity = Vec3::new(1.5, -0.5, 0.0);
    let (mut ball, mut center) = shot_from(0.0, 0.0, 0.0, velocity);
    let start = center;
    let ticks = 120;
    for _ in 0..ticks {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
    }
    assert!((ball.velocity() - velocity).length() < ROUNDING);
    let travelled = center - start;
    let expected = velocity * (ticks as f32 * TICK_SECS);
    assert!(
        (travelled - expected).length() < ROUNDING * 10.0,
        "{travelled} instead of {expected}"
    );
    assert_eq!(ball.angular_velocity(), Vec3::ZERO);
}

#[test]
fn a_ball_bounces_off_a_border_at_the_angle_its_restitution_gives() {
    // On ice, against a frictionless rail at x = 1: nothing spins the ball, the rail keeps the restitution of the
    // speed into it and all of the speed along it.
    let world = walled("ice", "rail");
    let tuning = tuning(&world);
    let rail = values("rail");
    let velocity = Vec3::new(1.0, 1.0, 0.0);
    let (mut ball, mut center) = shot_from(0.0, 0.0, 0.0, velocity);
    let mut contacts = Vec::new();
    for _ in 0..60 {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |event| {
            contacts.push(event);
        });
    }
    let after = ball.velocity();
    assert!(
        (after.x + velocity.x * rail.restitution).abs() < ROUNDING,
        "{after}"
    );
    assert!((after.y - velocity.y).abs() < ROUNDING, "{after}");
    assert!(after.z.abs() < ROUNDING, "{after}");
    match contacts.as_slice() {
        [
            BallEvent::Shot,
            BallEvent::Contact {
                surface,
                impact_speed_m_per_s,
            },
        ] => {
            assert_eq!(world.surface_name(*surface), "rail");
            assert!((impact_speed_m_per_s - velocity.x).abs() < ROUNDING);
        }
        other => panic!("expected one contact with the rail, got {other:?}"),
    }
    assert!(center.x < world::WALL_X_M - BALL_RADIUS_M + ROUNDING);
}

#[test]
fn a_ball_at_rest_on_flat_felt_never_moves() {
    let world = flat("felt");
    let tuning = tuning(&world);
    let rolled = roll_to_rest(
        &world,
        &tuning,
        Ball::new(),
        Vec3::new(0.3, 0.2, BALL_RADIUS_M),
    );
    assert_eq!(rolled.events, [BallEvent::Rest]);
    let (mut ball, mut center) = (rolled.ball, rolled.center);
    for _ in 0..600 {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |event| {
            panic!("a ball at rest saw {event:?}")
        });
    }
    assert_eq!(
        center.to_array().map(f32::to_bits),
        rolled.center.to_array().map(f32::to_bits)
    );
    assert_eq!(ball.velocity(), Vec3::ZERO);
    assert_eq!(ball.angular_velocity(), Vec3::ZERO);
    assert!(ball.is_at_rest());
}

#[test]
fn a_ball_stopped_in_flight_settles_and_rests_where_it_stands() {
    let world = flat("felt");
    let tuning = tuning(&world);
    let (mut ball, mut center) = shot_from(0.0, 0.0, 0.0, Vec3::new(3.0, 0.0, 1.0));
    for _ in 0..10 {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
    }
    let placed = Vec3::new(0.5, -0.5, BALL_RADIUS_M);
    ball.set_velocity(Vec3::ZERO);
    assert_eq!(ball.angular_velocity(), Vec3::ZERO);
    let rolled = roll_to_rest(&world, &tuning, ball, placed);
    assert!(
        rolled.center.distance(placed) < ROUNDING,
        "it rests at {}, not where it was put",
        rolled.center
    );
    assert!(!rolled.events.contains(&BallEvent::Shot));
}

#[test]
fn a_ball_knows_the_surface_it_rolls_on_and_none_in_the_air() {
    let world = flat("felt");
    let tuning = tuning(&world);
    let mut ball = Ball::new();
    let mut center = Vec3::new(0.0, 0.0, BALL_RADIUS_M + 0.5);
    ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
    assert_eq!(ball.ground(), None);
    let rolled = roll_to_rest(&world, &tuning, ball, center);
    let felt = rolled.ball.ground().expect("it rests on the felt");
    assert_eq!(world.surface_name(felt), "felt");
}

#[test]
fn a_gentle_slope_holds_a_ball_and_a_steep_one_rolls_it_down() {
    let felt = values("felt");
    // A rise over run under the felt's rolling resistance holds the ball; above it, the ball rolls down.
    let gentle = Slope::new("felt", felt.rolling_resistance * 0.8);
    let start = gentle.resting_at(0.0, 0.0);
    let held = roll_to_rest(&gentle.world, &tuning(&gentle.world), Ball::new(), start);
    assert!(held.ticks < 60, "held after {} ticks", held.ticks);
    assert!(
        (held.center - start).length() < 1e-3,
        "{} from {start}",
        held.center
    );

    let steep = Slope::new("felt", felt.rolling_resistance * 1.5);
    let tuning = tuning(&steep.world);
    let (mut ball, mut center) = (Ball::new(), steep.resting_at(0.0, 0.0));
    let ticks = 60;
    for _ in 0..ticks {
        ball.advance(&mut center, &steep.world, &tuning, TICK_SECS, &mut |_| {});
    }
    assert!(!ball.is_at_rest());
    // Down the slope at 5/7 of gravity's pull along it, less 5/7 of its rolling resistance.
    let cos = 1.0 / (1.0 + steep.rise * steep.rise).sqrt();
    let accel = 5.0 / 7.0 * gravity() * (steep.rise - felt.rolling_resistance) * cos;
    let expected = accel * ticks as f32 * TICK_SECS;
    let speed = ball.velocity().length();
    assert!(
        (speed - expected).abs() < expected * 0.02,
        "{speed} m/s instead of {expected} m/s"
    );
    assert!(ball.velocity().x < 0.0, "it rolls down, towards -X");
}

/// Rolls a ball from rest at `start` down a slope of felt rising by `rise` meters per meter, for `descent_m`
/// along it: it moves at every tick by what its speed gives, and gains the energy physics gives.
fn assert_rolls_down_as_physics_gives(
    world: &StaticWorld,
    tuning: &BallTuning,
    start: Vec3,
    rise: f32,
    descent_m: f32,
) {
    let (mut ball, mut center) = (Ball::new(), start);
    while center.distance(start) < descent_m {
        let (before, slowest) = (center, ball.velocity().length());
        ball.advance(&mut center, world, tuning, TICK_SECS, &mut |_| {});
        // It speeds up all along: it covers at least what its speed before the tick gives, at most what its
        // speed after it gives.
        let moved = center.distance(before);
        let fastest = ball.velocity().length();
        assert!(
            moved >= slowest * TICK_SECS - ROUNDING && moved <= fastest * TICK_SECS + ROUNDING,
            "at {center}, it moves by {moved} m in a tick, from {slowest} m/s to {fastest} m/s"
        );
    }
    // Down the slope at 5/7 of gravity's pull along it, less 5/7 of its rolling resistance.
    let cos = 1.0 / (1.0 + rise * rise).sqrt();
    let accel = 5.0 / 7.0 * gravity() * (rise - values("felt").rolling_resistance) * cos;
    let expected = 2.0 * accel * center.distance(start);
    let speed_squared = ball.velocity().length_squared();
    assert!(
        (speed_squared - expected).abs() < expected * ENERGY_PRECISION,
        "on a rise of {rise}, {speed_squared} m²/s² instead of {expected} m²/s²"
    );
}

#[test]
fn a_ball_rolling_down_a_slope_moves_at_every_tick_and_gains_the_energy_physics_gives() {
    for rise in [0.1, 0.2, 0.37] {
        let slope = Slope::new("felt", rise);
        for substeps in [1, 4, 8] {
            let tuning = tuning_with_substeps(&slope.world, substeps);
            let start = slope.resting_at(0.0, 0.0);
            assert_rolls_down_as_physics_gives(&slope.world, &tuning, start, rise, 2.0);
        }
    }
}

#[test]
fn a_ball_rolls_down_the_slope_piece_as_physics_gives() {
    let kit = Kit::load();
    let world = kit.world(&[(Piece::Slope, Vec3::ZERO, fresnel_app::Turn::new(0))]);
    // Dropped onto the felt near the top of the piece, which rises along +Y: where it lands, the felt's normal
    // gives its rise.
    let above = Vec3::new(0.0, 0.4, 1.0);
    let drop = Vec3::new(0.0, 0.0, -1.0);
    let felt = world
        .sweep_sphere(above, BALL_RADIUS_M, drop)
        .expect("the felt is under the ball");
    let rise = -felt.normal.y / felt.normal.z;
    let start = above + drop * felt.time;
    assert_rolls_down_as_physics_gives(&world, &tuning(&world), start, rise, 0.8);
}

#[test]
fn a_ball_slides_along_a_rail_off_the_axes_without_slowing() {
    // On ice, pressed onto a frictionless rail slower than a bounce: it slides along it, and nothing slows it.
    for (x, y) in [(0.8, 0.6), (0.6, -0.8), (-0.28, 0.96), (0.96, 0.28)] {
        let along = Vec3::new(x, y, 0.0);
        let away = Vec3::new(y, -x, 0.0);
        let world = railed("ice", "rail", along);
        let tuning = tuning(&world);
        let speed = 1.5;
        let mut ball = Ball::new();
        ball.shoot(along * speed - away * 0.1);
        let mut center = away * BALL_RADIUS_M + Vec3::new(0.0, 0.0, BALL_RADIUS_M);
        for _ in 0..120 {
            let before = center;
            ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |event| {
                assert_eq!(event, BallEvent::Shot, "it slides, without a bounce");
            });
            let moved = center - before;
            assert!(
                (moved - along * (speed * TICK_SECS)).length() < ROUNDING,
                "along {along} at {center}, it moves by {moved} in a tick"
            );
            assert!((center.dot(away) - BALL_RADIUS_M).abs() < ROUNDING);
        }
        assert!((ball.velocity() - along * speed).length() < ROUNDING);
    }
}

#[test]
fn a_shot_on_the_test_hole_moves_at_every_tick() {
    // Over the hump, the kicker and the turn's rails: but for the ticks of its bounces, where it turns back, the
    // ball covers what the slowest of its speeds before and after the tick gives.
    let kit = Kit::load();
    let world = kit.world(&kit::hole());
    let tuning = tuning(&world);
    let (mut ball, mut center) = shot_from(0.0, -0.2, world::TEE_M, Vec3::new(0.0, 3.5, 0.0));
    let mut ticks = 0;
    while !ball.is_at_rest() {
        assert!(ticks as f32 * TICK_SECS < MAX_ROLL_SECS, "it never rests");
        let (before, speed) = (center, ball.velocity().length());
        let mut bounced = false;
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |event| {
            bounced |= matches!(event, BallEvent::Contact { .. });
        });
        ticks += 1;
        let slowest = speed.min(ball.velocity().length());
        let moved = center.distance(before);
        assert!(
            bounced || moved >= slowest * TICK_SECS * LEAST_MOVE_SHARE - ROUNDING,
            "at {center}, it moves by {moved} m in a tick at {slowest} m/s"
        );
    }
}

#[test]
fn the_cup_takes_a_slow_ball_and_lets_a_fast_one_run_over() {
    let kit = Kit::load();
    let world = kit.world(&[(Piece::Cup, Vec3::ZERO, fresnel_app::Turn::new(0))]);
    let tuning = tuning(&world);
    for (speed, drops_in) in [(0.6, true), (1.0, true), (2.5, false), (3.5, false)] {
        let (mut ball, mut center) = shot_from(0.0, -0.2, FELT_M, Vec3::new(0.0, speed, 0.0));
        for _ in 0..120 {
            ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
        }
        let is_in = center.truncate().length() < world::CUP_RADIUS_M && center.z < FELT_M;
        assert_eq!(is_in, drops_in, "at {speed} m/s, the ball ends at {center}");
    }
}

#[test]
fn the_strongest_shot_never_goes_through_a_rail() {
    let kit = Kit::load();
    let world = kit.world(&[(Piece::End, Vec3::ZERO, fresnel_app::Turn::new(0))]);
    let tuning = tuning(&world);
    // Far faster than a shot: 20 m/s, a third of a meter per tick.
    let (mut ball, mut center) = shot_from(0.0, -0.3, FELT_M, Vec3::new(0.0, 20.0, 0.0));
    for _ in 0..120 {
        ball.advance(&mut center, &world, &tuning, TICK_SECS, &mut |_| {});
        assert!(
            center.y < world::END_RAIL_Y_M - BALL_RADIUS_M + ROUNDING,
            "through, at {center}"
        );
    }
}

#[test]
fn a_shot_on_the_test_hole_rests_at_the_same_point_bit_for_bit() {
    let kit = Kit::load();
    let world = kit.world(&kit::hole());
    let tuning = tuning(&world);
    let (ball, start) = shot_from(0.0, -0.2, world::TEE_M, Vec3::new(0.0, 3.5, 0.0));
    let rolled = roll_to_rest(&world, &tuning, ball, start);
    // Stored from a run on Windows, compared on every CI runner.
    assert_eq!(
        rolled.center.to_array().map(f32::to_bits),
        world::HOLE_REST_BITS,
        "rested at {}",
        rolled.center
    );
}
