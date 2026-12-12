//! The static world's queries against the test kit's pieces, as Blender exported them (ADR 0056): a ball meets
//! each piece's felt, rails, cup and post where they are, turned with their piece; it rolls across seams and the
//! diagonals of quads without a bump, and pivots over a real edge.

mod kit;
mod system;

use fresnel_app::Turn;
use fresnel_core::math::{Ray, Vec3};
use fresnel_physics::{PlacedMesh, StaticWorld, SweepHit};
use kit::{BALL_RADIUS_M, FELT_M, Kit, Piece};

/// Precision of the expected points and normals, in meters or as a unit vector's components: what the export's
/// `f32` give after a placement and a few operations.
const PRECISION: f32 = 1e-5;
/// Height a ball is dropped from, above a piece's origin.
const DROP_HEIGHT_M: f32 = 1.0;
/// A place on the lane of every piece: clear of the tee mat, the kicker, the cup, the post and the turn's corners.
const ON_THE_LANE: Vec3 = Vec3::new(0.3, -0.3, 0.0);
/// Half the width of the lane between the rails.
const LANE_HALF_WIDTH_M: f32 = 0.42;
/// Height the slope rises by, from its -Y edge to its +Y edge, over its 1 m.
const SLOPE_RISE_M: f32 = 0.1;
/// Height of the cup's bottom, above its piece's origin.
const CUP_BOTTOM_M: f32 = 0.02;
/// Half the side of the box standing for the post.
const POST_HALF_SIDE_M: f32 = 0.09;

fn assert_near(actual: Vec3, expected: Vec3) {
    assert!(
        actual.distance(expected) < PRECISION,
        "{actual} instead of {expected}"
    );
}

/// A world of `piece` alone, at the origin, turned by `turn`.
fn alone(kit: &Kit, piece: Piece, turn: Turn) -> StaticWorld {
    kit.world(&[(piece, Vec3::ZERO, turn)])
}

/// The ball dropped onto `place`, from above.
fn drop_onto(world: &StaticWorld, place: Vec3) -> Option<SweepHit> {
    let above = Vec3::new(place.x, place.y, DROP_HEIGHT_M);
    world.sweep_sphere(above, BALL_RADIUS_M, Vec3::new(0.0, 0.0, -DROP_HEIGHT_M))
}

/// Height of the felt of `piece` (unturned) at `y`.
fn felt_height(piece: Piece, y: f32) -> f32 {
    if piece == Piece::Slope {
        FELT_M + SLOPE_RISE_M * (y + 0.5)
    } else {
        FELT_M
    }
}

#[test]
fn every_piece_holds_a_ball_dropped_on_its_lane_however_turned() {
    let kit = Kit::load();
    for piece in Piece::ALL {
        for turns in 0..4 {
            let turn = Turn::new(turns);
            let world = alone(&kit, piece, turn);
            let place = turn.apply(ON_THE_LANE);
            let hit = drop_onto(&world, place)
                .unwrap_or_else(|| panic!("{piece:?} turned {turns}: the ball falls through"));
            assert_eq!(world.surface_name(hit.surface), "felt", "{piece:?}");
            let normal = if piece == Piece::Slope {
                turn.apply(Vec3::new(0.0, -SLOPE_RISE_M, 1.0).normalize())
            } else {
                Vec3::Z
            };
            assert_near(hit.normal, normal);
            // The ball falls straight down, and touches the felt under its center, along the normal.
            let touched = place - normal * BALL_RADIUS_M;
            let unturned_y = Turn::new(4 - turns).apply(touched).y;
            assert_near(
                hit.point,
                Vec3::new(touched.x, touched.y, felt_height(piece, unturned_y)),
            );
        }
    }
}

#[test]
fn a_ball_dropped_beside_a_piece_falls_past_it() {
    let kit = Kit::load();
    for piece in Piece::ALL {
        let world = alone(&kit, piece, Turn::new(0));
        for beside in [Vec3::new(0.55, 0.0, 0.0), Vec3::new(0.0, -0.55, 0.0)] {
            assert_eq!(drop_onto(&world, beside), None, "{piece:?} at {beside}");
        }
    }
}

#[test]
fn rails_stop_a_ball_rolling_across_the_lane() {
    let kit = Kit::load();
    // The turn has no rail at +X, where its lane goes out.
    let railed = Piece::ALL.into_iter().filter(|&piece| piece != Piece::Turn);
    for piece in railed {
        let world = alone(&kit, piece, Turn::new(0));
        // Behind the tee mat, which stands a little above the felt.
        let start = Vec3::new(0.0, -0.4, felt_height(piece, -0.4) + BALL_RADIUS_M);
        for side in [-1.0, 1.0] {
            let hit = world
                .sweep_sphere(start, BALL_RADIUS_M, Vec3::new(side, 0.0, 0.0))
                .unwrap_or_else(|| panic!("{piece:?}: the ball goes through the rail at {side}"));
            assert_eq!(world.surface_name(hit.surface), "wood", "{piece:?}");
            assert_near(hit.normal, Vec3::new(-side, 0.0, 0.0));
            assert!(
                (hit.point.x - side * LANE_HALF_WIDTH_M).abs() < PRECISION,
                "{piece:?}: {}",
                hit.point
            );
            assert!((hit.time - (LANE_HALF_WIDTH_M - BALL_RADIUS_M)).abs() < PRECISION);
        }
    }
}

#[test]
fn the_closing_rail_turns_with_its_piece() {
    let kit = Kit::load();
    for turns in 0..4 {
        let turn = Turn::new(turns);
        let world = alone(&kit, Piece::End, turn);
        let ahead = turn.apply(Vec3::Y);
        let start = Vec3::new(0.0, 0.0, FELT_M + BALL_RADIUS_M);
        let hit = world
            .sweep_sphere(start, BALL_RADIUS_M, ahead)
            .expect("the closing rail stops the ball");
        assert_eq!(world.surface_name(hit.surface), "wood");
        assert_near(hit.normal, -ahead);
        assert_near(hit.point, start + ahead * LANE_HALF_WIDTH_M);
    }
}

#[test]
fn a_ball_dropped_into_the_cup_lands_on_its_bottom() {
    let kit = Kit::load();
    let world = alone(&kit, Piece::Cup, Turn::new(1));
    let hit = drop_onto(&world, Vec3::ZERO).expect("the cup has a bottom");
    assert_eq!(world.surface_name(hit.surface), "stone");
    assert_near(hit.point, Vec3::new(0.0, 0.0, CUP_BOTTOM_M));
    assert_near(hit.normal, Vec3::Z);
}

#[test]
fn the_post_stops_a_ball_rolling_at_it() {
    let kit = Kit::load();
    let world = alone(&kit, Piece::Post, Turn::new(0));
    let start = Vec3::new(0.0, -0.3, FELT_M + BALL_RADIUS_M);
    let hit = world
        .sweep_sphere(start, BALL_RADIUS_M, Vec3::Y)
        .expect("the post stops the ball");
    assert_eq!(world.surface_name(hit.surface), "stone");
    assert_near(hit.normal, -Vec3::Y);
    assert!(
        (hit.point.y + POST_HALF_SIDE_M).abs() < PRECISION,
        "{}",
        hit.point
    );
}

/// Straight pieces in a row along Y, every other one turned around, so that their seams meet triangles cut along
/// different diagonals.
fn straight_row(kit: &Kit) -> StaticWorld {
    let layout: Vec<_> = (0..4)
        .map(|row| {
            (
                Piece::Straight,
                kit::tile_center((0, row)),
                Turn::new(2 * (row as u8 % 2)),
            )
        })
        .collect();
    kit.world(&layout)
}

#[test]
fn a_rolling_ball_crosses_seams_and_diagonals_without_a_bump() {
    let kit = Kit::load();
    let world = straight_row(&kit);
    // Resting on the felt, and sunk into it by a little rounding.
    for sunk_m in [0.0, 1e-5] {
        let start = Vec3::new(-0.3, -0.4, FELT_M + BALL_RADIUS_M - sunk_m);
        for motion in [Vec3::new(0.0, 3.0, 0.0), Vec3::new(0.6, 3.0, 0.0)] {
            let hit = world.sweep_sphere(start, BALL_RADIUS_M, motion);
            assert_eq!(hit, None, "sunk by {sunk_m}, rolling by {motion}");
        }
    }
    // Landing right on a seam, or on a diagonal, it meets the felt straight up.
    for place in [
        Vec3::new(0.1, 0.5, 0.0),
        Vec3::new(0.1, 1.5, 0.0),
        Vec3::ZERO,
    ] {
        let hit = drop_onto(&world, place).expect("the ball lands");
        assert_eq!(hit.normal, Vec3::Z, "on {place}: {hit:?}");
    }
}

#[test]
fn a_ball_on_a_seam_or_a_diagonal_feels_the_felt_flat() {
    let kit = Kit::load();
    let world = straight_row(&kit);
    let mut contacts = Vec::new();
    // Along the lane over the seams, and across it over the diagonals, clear of the rails, a little sunk into
    // the felt.
    let along = (0..=300).map(|step| Vec3::new(0.1, -0.4 + step as f32 * 0.01, 0.0));
    let across = (0..=76).map(|step| Vec3::new(-0.38 + step as f32 * 0.01, 0.5, 0.0));
    for place in along.chain(across) {
        let center = place + Vec3::Z * (FELT_M + BALL_RADIUS_M - 1e-4);
        world.sphere_contacts(center, BALL_RADIUS_M, &mut contacts);
        assert!(!contacts.is_empty(), "no contact at {center}");
        for contact in &contacts {
            assert_eq!(contact.normal, Vec3::Z, "at {center}: {contact:?}");
            assert_eq!(world.surface_name(contact.surface), "felt");
        }
    }
}

/// Up a slope and down the next, turned around: the crest runs along X at y = 0.5, between faces leaning forward
/// and back by 5.7°.
fn hump(kit: &Kit) -> StaticWorld {
    kit.world(&[
        (Piece::Slope, kit::tile_center((0, 0)), Turn::new(0)),
        (Piece::Slope, kit::tile_center((0, 1)), Turn::new(2)),
    ])
}

#[test]
fn a_ball_pivots_over_the_crest_of_a_hump() {
    let kit = Kit::load();
    let world = hump(&kit);
    let crest_m = FELT_M + SLOPE_RISE_M;
    let mut contacts = Vec::new();
    // Over the crest, touching it: the contact pushes the ball from the crest, along a normal that turns from
    // leaning back to leaning forward, through straight up, which neither face has.
    let mut normals_y = Vec::new();
    for step in -10..=10 {
        let offset = step as f32 * 0.001;
        let height = (BALL_RADIUS_M * BALL_RADIUS_M - offset * offset).sqrt();
        let center = Vec3::new(0.0, 0.5 + offset, crest_m + height - 1e-6);
        world.sphere_contacts(center, BALL_RADIUS_M, &mut contacts);
        let on_crest = contacts
            .iter()
            .find(|contact| (contact.point.y - 0.5).abs() < PRECISION)
            .unwrap_or_else(|| panic!("the ball touches the crest at {center}"));
        assert_near(on_crest.normal, (center - on_crest.point).normalize());
        normals_y.push(on_crest.normal.y);
    }
    assert!(normals_y.is_sorted(), "{normals_y:?}");
    assert!(normals_y[0] < 0.0 && normals_y[20] > 0.0, "{normals_y:?}");
    assert!(normals_y[10].abs() < PRECISION, "{normals_y:?}");
}

/// How far a ball pressed onto the hump rolls, and falls, at each step, in meters: a shot's substep.
const STEP_M: f32 = 0.02;
const FALL_PER_STEP_M: f32 = 0.01;
/// How many times a step slides along what it meets before it ends.
const MAX_SLIDES: usize = 4;
/// How deep a ball may sink into the felt by rounding, in meters.
const ROUNDING_DEPTH_M: f32 = 1e-5;

#[test]
fn a_ball_pressed_onto_a_hump_never_sinks_into_it() {
    let kit = Kit::load();
    let world = hump(&kit);
    let mut contacts = Vec::new();
    // Dropped onto the foot of the hump, then rolling over it and down, straight or aslant, each step pressed
    // down onto the felt and sliding along it, as a shot's substeps do: a sphere touching the felt to a rounding
    // error must not go through it.
    for start_x in [-0.15, 0.0, 0.1] {
        for sideways in [-0.1, -0.04, 0.0, 0.06] {
            let heading = Vec3::new(sideways, 1.0, 0.0).normalize();
            let mut center = Vec3::new(start_x, -0.45, FELT_M + SLOPE_RISE_M + BALL_RADIUS_M);
            while center.y < 1.4 {
                let mut motion = heading * STEP_M - Vec3::Z * FALL_PER_STEP_M;
                for _ in 0..MAX_SLIDES {
                    let Some(hit) = world.sweep_sphere(center, BALL_RADIUS_M, motion) else {
                        center += motion;
                        break;
                    };
                    assert!(
                        hit.normal.z > 0.9,
                        "a wall on the felt at {center}: {hit:?}"
                    );
                    center += motion * hit.time;
                    let rest = motion * (1.0 - hit.time);
                    motion = rest - hit.normal * rest.dot(hit.normal);
                }
                world.sphere_contacts(center, BALL_RADIUS_M, &mut contacts);
                for contact in &contacts {
                    assert!(
                        contact.depth_m < ROUNDING_DEPTH_M,
                        "sunk into the felt at {center}: {contact:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_ray_finds_the_ground_under_the_cursor() {
    let kit = Kit::load();
    let world = kit.world(&kit::hole());
    // From a camera above the hole, looking down at an angle onto the straight piece's felt.
    let target = Vec3::new(0.2, 1.1, FELT_M);
    let direction = Vec3::new(-1.0, 1.0, -1.2).normalize();
    let origin = target - direction * 10.0;
    let hit = world
        .cast_ray(Ray::new(origin, direction))
        .expect("the ray meets the felt");
    assert_near(hit.point, target);
    assert!((hit.distance_m - 10.0).abs() < PRECISION);
    assert_near(hit.normal, Vec3::Z);
    assert_eq!(world.surface_name(hit.surface), "felt");
    // Looking away, or beside the hole.
    assert_eq!(world.cast_ray(Ray::new(origin, -direction)), None);
    assert_eq!(
        world.cast_ray(Ray::new(Vec3::new(8.0, 8.0, 5.0), -Vec3::Z)),
        None
    );
}

#[test]
fn a_ray_meets_triangles_from_below_too() {
    let kit = Kit::load();
    let world = alone(&kit, Piece::Straight, Turn::new(0));
    let hit = world
        .cast_ray(Ray::new(Vec3::new(0.0, 0.0, -1.0), Vec3::Z))
        .expect("the base's bottom is met from below");
    assert_near(hit.point, Vec3::ZERO);
    assert_near(hit.normal, -Vec3::Z);
}

#[test]
fn the_seams_of_a_hole_are_welded_and_its_inner_faces_dropped() {
    let kit = Kit::load();
    let mut world = StaticWorld::new();
    let layout = kit::hole();
    let summary =
        world.bake(
            layout
                .iter()
                .map(|&(piece, position, turn)| fresnel_physics::PlacedMesh {
                    mesh: kit.mesh(piece),
                    position,
                    turn,
                }),
        );
    assert_eq!(summary.pieces, layout.len());
    assert!(summary.welded_vertices > 0);
    assert!(summary.inner_faces > 0);
    assert_eq!(summary.triangles, world.triangle_count());
}

#[test]
fn an_empty_world_has_nothing_to_meet() {
    let world = StaticWorld::new();
    let mut contacts = vec![];
    world.sphere_contacts(Vec3::ZERO, BALL_RADIUS_M, &mut contacts);
    assert!(contacts.is_empty());
    assert_eq!(world.sweep_sphere(Vec3::ZERO, BALL_RADIUS_M, Vec3::X), None);
    assert_eq!(world.cast_ray(Ray::new(Vec3::Z, -Vec3::Z)), None);
}

#[test]
fn a_placed_mesh_gives_its_triangles_where_its_piece_stands_turned_with_it() {
    let kit = Kit::load();
    let mesh = kit.mesh(Piece::Straight);
    let (position, turn) = (Vec3::new(3.0, -2.0, 0.5), Turn::new(1));
    let placed = PlacedMesh {
        mesh,
        position,
        turn,
    };
    assert_eq!(placed.triangles().count(), mesh.triangles().len());
    for ((corners, surface), triangle) in placed.triangles().zip(mesh.triangles()) {
        assert_eq!(surface, mesh.surface(triangle));
        for (placed, modeled) in corners.into_iter().zip(mesh.corners(triangle)) {
            assert_near(placed, position + turn.apply(modeled));
        }
    }
    assert!(placed.triangles().any(|(_, surface)| surface == "felt"));
}
