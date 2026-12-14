//! Turning an entity around a vertical axis, through its components' saved forms: its position turns around the
//! axis, a piece of the static world turns with it (its `Turn`, its trigger zone's sides), a sprite without a
//! `Turn` faces the new way, spot and area lights shine the new way, and a volume's box and a decal turn with it.
//! Placing a group turned (R) and the rotation gizmo both turn entities so.

use std::f32::consts::FRAC_PI_2;

use fresnel_app::{Position, Turn};
use fresnel_assets::{SceneComponent, SceneValue, ValueStep};
use fresnel_core::math::{Quat, Vec3};
use fresnel_physics::Trigger;
use fresnel_render::{AnimatedSprite, AreaLight, Decal, SpotLight};
use fresnel_volumes::Volume;

use crate::history::Components;
use crate::saved_values::{number_at, point_of, set_number_at, set_point, swap_numbers};
use crate::volume_values::BOX_HEADING;

/// Quarter turns in a whole turn.
pub(crate) const QUARTERS: u8 = 4;
/// Degrees in a whole turn.
const WHOLE_TURN_DEG: f64 = 360.0;
/// Degrees in a quarter turn.
pub(crate) const QUARTER_TURN_DEG: f64 = 90.0;
/// Where a trigger zone's size along X lies in its saved form; along Y, the next element.
const TRIGGER_SIZE_X: [ValueStep; 2] = [ValueStep::Field("size_m"), ValueStep::Element(0)];
const TRIGGER_SIZE_Y: [ValueStep; 2] = [ValueStep::Field("size_m"), ValueStep::Element(1)];
/// Where a sprite's heading lies in its saved form, in degrees.
pub(crate) const SPRITE_HEADING: [ValueStep; 1] = [ValueStep::Field("heading_deg")];
/// Where the heading of a spot or an area light's aim, or a decal's, lies in its saved form, in degrees.
pub(crate) const AIM_HEADING: [ValueStep; 1] = [ValueStep::Field("aim_heading_deg")];

/// A turn around a vertical axis, counterclockwise seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Rotation {
    /// Whole quarter turns: positions turn exactly, pieces turn with their `Turn`.
    Quarters(u8),
    /// Any angle, in radians: pieces' `Turn` and trigger zones, which only turn by quarters, stay.
    Free(f32),
}

impl Rotation {
    /// `offset`, from the axis, turned.
    fn apply(self, offset: Vec3) -> Vec3 {
        match self {
            Self::Quarters(quarters) => Turn::new(quarters).apply(offset),
            Self::Free(angle) => Quat::from_rotation_z(angle) * offset,
        }
    }

    /// The turn in degrees.
    fn degrees(self) -> f64 {
        match self {
            Self::Quarters(quarters) => f64::from(quarters) * QUARTER_TURN_DEG,
            Self::Free(angle) => f64::from(angle.to_degrees()),
        }
    }
}

/// Turns the entity of `components` by `rotation` around the vertical axis through `pivot`.
pub(crate) fn turn(components: &mut Components, pivot: Vec3, rotation: Rotation) {
    let has_turn = components.iter().any(|(name, _)| *name == Turn::NAME);
    for (name, value) in components.iter_mut() {
        match (*name, rotation) {
            (Position::NAME, _) => {
                if let Some(point) = point_of(value) {
                    set_point(value, pivot + rotation.apply(point - pivot));
                }
            }
            (Turn::NAME, Rotation::Quarters(quarters)) => {
                if let Some(now) = number_at(value, &[]) {
                    set_number_at(
                        value,
                        &[],
                        (now + f64::from(quarters)) % f64::from(QUARTERS),
                    );
                }
            }
            (Trigger::NAME, Rotation::Quarters(quarters)) if quarters % 2 == 1 => {
                swap_numbers(value, &TRIGGER_SIZE_X, &TRIGGER_SIZE_Y);
            }
            (AnimatedSprite::NAME, _) if !has_turn => {
                turn_heading(value, &SPRITE_HEADING, rotation)
            }
            (SpotLight::NAME | AreaLight::NAME | Decal::NAME, _) => {
                turn_heading(value, &AIM_HEADING, rotation);
            }
            (Volume::NAME, _) => turn_heading(value, &BOX_HEADING, rotation),
            _ => {}
        }
    }
}

/// Turns the compass heading at `path` in `value`, in degrees, by `rotation`.
fn turn_heading(value: &mut SceneValue, path: &[ValueStep], rotation: Rotation) {
    if let Some(heading) = number_at(value, path) {
        // A compass heading grows clockwise: turning counterclockwise takes from it.
        let turned = (heading - rotation.degrees()).rem_euclid(WHOLE_TURN_DEG);
        set_number_at(value, path, turned);
    }
}

/// The quarter turns nearest `angle`, in radians counterclockwise, as a signed count: -1 for a quarter turn
/// clockwise.
pub(crate) fn nearest_quarters(angle: f32) -> i32 {
    (angle / FRAC_PI_2).round() as i32
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, Shape};

    use super::*;

    /// Largest rounding error accepted on positions, in meters, and headings, in degrees.
    const TOLERANCE: f64 = 1e-4;

    fn vec3(x: f32, y: f32, z: f32) -> SceneValue {
        let number = |value| SceneValue::Number(Number::F32(value));
        SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![number(x), number(y), number(z)]),
        }
    }

    fn sprite(heading_deg: f32) -> SceneValue {
        SceneValue::Struct {
            name: "SavedAnimatedSprite",
            shape: Shape::Fields(vec![(
                "heading_deg",
                SceneValue::Number(Number::F32(heading_deg)),
            )]),
        }
    }

    fn trigger(x: f32, y: f32) -> SceneValue {
        SceneValue::Struct {
            name: "SavedTrigger",
            shape: Shape::Fields(vec![("size_m", vec3(x, y, 0.4))]),
        }
    }

    fn component<'a>(components: &'a Components, name: &str) -> &'a SceneValue {
        &components
            .iter()
            .find(|(held, _)| *held == name)
            .expect("held")
            .1
    }

    fn assert_point(components: &Components, expected: Vec3) {
        let point = point_of(component(components, Position::NAME)).expect("a position");
        assert!(point.distance(expected) < TOLERANCE as f32, "{point}");
    }

    #[test]
    fn a_quarter_turn_turns_the_piece_its_place_and_its_zone() {
        let mut piece: Components = vec![
            (Position::NAME, vec3(3.0, 2.0, 0.5)),
            (Turn::NAME, SceneValue::Number(Number::U8(3))),
            (AnimatedSprite::NAME, sprite(0.0)),
            (Trigger::NAME, trigger(2.0, 1.0)),
        ];
        turn(&mut piece, Vec3::new(2.0, 2.0, 0.0), Rotation::Quarters(1));
        assert_point(&piece, Vec3::new(2.0, 3.0, 0.5));
        assert_eq!(
            component(&piece, Turn::NAME),
            &SceneValue::Number(Number::U8(0))
        );
        assert_eq!(
            component(&piece, AnimatedSprite::NAME),
            &sprite(0.0),
            "its Turn faces it"
        );
        assert_eq!(component(&piece, Trigger::NAME), &trigger(1.0, 2.0));
    }

    #[test]
    fn a_sprite_without_a_turn_faces_the_new_way() {
        let mut hero: Components = vec![
            (Position::NAME, vec3(1.0, 0.0, 0.0)),
            (AnimatedSprite::NAME, sprite(30.0)),
        ];
        turn(&mut hero, Vec3::ZERO, Rotation::Quarters(1));
        assert_point(&hero, Vec3::new(0.0, 1.0, 0.0));
        let heading = |hero: &Components| {
            number_at(component(hero, AnimatedSprite::NAME), &SPRITE_HEADING).expect("a heading")
        };
        assert!(
            (heading(&hero) - 300.0).abs() < TOLERANCE,
            "clockwise grows"
        );
        turn(&mut hero, Vec3::ZERO, Rotation::Free(-45_f32.to_radians()));
        assert_point(
            &hero,
            Vec3::new(
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2,
                0.0,
            ),
        );
        assert!((heading(&hero) - 345.0).abs() < TOLERANCE);
    }

    #[test]
    fn a_light_turns_its_aim_with_its_piece() {
        let aim = |heading_deg: f32| SceneValue::Struct {
            name: "SavedSpotLight",
            shape: Shape::Fields(vec![(
                "aim_heading_deg",
                SceneValue::Number(Number::F32(heading_deg)),
            )]),
        };
        let mut lamp: Components = vec![
            (Turn::NAME, SceneValue::Number(Number::U8(0))),
            (SpotLight::NAME, aim(30.0)),
            (AreaLight::NAME, aim(0.0)),
        ];
        turn(&mut lamp, Vec3::ZERO, Rotation::Quarters(1));
        assert_eq!(component(&lamp, SpotLight::NAME), &aim(300.0));
        assert_eq!(component(&lamp, AreaLight::NAME), &aim(270.0));
    }

    #[test]
    fn a_volume_s_box_and_a_decal_turn_with_their_entity() {
        let crypt = fresnel_volumes::SavedVolume::from(&Volume::new(
            fresnel_volumes::VolumeShape::named("Box").expect("a box"),
        ));
        let pit = fresnel_volumes::SavedVolume::from(&Volume::new(
            fresnel_volumes::VolumeShape::named("Sphere").expect("a sphere"),
        ));
        let value = |saved| SceneValue::of(&saved).expect("captured");
        let mut turned: Components = vec![
            (Volume::NAME, value(crypt)),
            (
                Decal::NAME,
                SceneValue::Struct {
                    name: "SavedDecal",
                    shape: Shape::Fields(vec![(
                        "aim_heading_deg",
                        SceneValue::Number(Number::F32(10.0)),
                    )]),
                },
            ),
        ];
        turn(&mut turned, Vec3::ZERO, Rotation::Quarters(1));
        let heading = |index: usize, path: &[ValueStep]| {
            number_at(&turned[index].1, path).expect("a heading")
        };
        assert!((heading(0, &BOX_HEADING) - 270.0).abs() < TOLERANCE);
        assert!((heading(1, &AIM_HEADING) - 280.0).abs() < TOLERANCE);
        let mut round: Components = vec![(Volume::NAME, value(pit))];
        let before = round.clone();
        turn(&mut round, Vec3::ZERO, Rotation::Quarters(1));
        assert_eq!(round, before, "a sphere has no heading");
    }

    #[test]
    fn a_free_turn_leaves_turns_and_zones() {
        let mut piece: Components = vec![
            (Turn::NAME, SceneValue::Number(Number::U8(1))),
            (Trigger::NAME, trigger(2.0, 1.0)),
        ];
        let before = piece.clone();
        turn(&mut piece, Vec3::ZERO, Rotation::Free(FRAC_PI_2));
        assert_eq!(piece, before);
    }

    #[test]
    fn angles_round_to_the_nearest_quarter_turns() {
        assert_eq!(nearest_quarters(1.7), 1);
        assert_eq!(nearest_quarters(-0.9), -1);
        assert_eq!(nearest_quarters(0.3), 0);
    }
}
