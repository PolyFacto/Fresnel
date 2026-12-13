//! An area light's rectangle: its outline, veiled when its lit side faces the camera, and a line from its center
//! the way its lit side faces. A knob on the middle of each side sizes it: dragging one moves that side and the
//! opposite one as much the other way, so that the rectangle keeps its center, the entity's position; with Shift
//! held, the dragged side alone moves and the position half as far. The other selected area lights grow by as
//! much; by steps of heights while the grid snaps. The dome turns it (`dome`).

use egui::Color32;
use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_render::{AreaLight, Color};

use super::dome::AIM_ELEVATION;
use super::lights::{POOL_OPACITY, RANGE};
use super::marks::Mark;
use super::{Dragged, Gesture, Handle, Selected, SideSizing, Sight};
use crate::icons::LIGHT_COLOR;
use crate::turning::AIM_HEADING;

/// How long the line showing the way an area light's lit side faces is, on the screen, in points.
const FACING_LENGTH: f32 = 30.0;

/// Which of an area light's sizes a side changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dimension {
    Width,
    Height,
}

impl Dimension {
    /// Where the size lies in an area light's saved form, in meters.
    fn path(self) -> [ValueStep; 1] {
        match self {
            Self::Width => [ValueStep::Field("width_m")],
            Self::Height => [ValueStep::Field("height_m")],
        }
    }

    /// The way it runs on `light`, a unit vector of the world.
    fn direction(self, light: &AreaLight) -> Vec3 {
        match self {
            Self::Width => light.right(),
            Self::Height => height_way(light),
        }
    }

    /// Its name, as the drag shows it.
    fn name(self) -> &'static str {
        match self {
            Self::Width => "width",
            Self::Height => "height",
        }
    }
}

/// A side of the area light of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Side {
    /// The entity's number.
    number: u32,
    /// The size it changes: the width for the sides at its ends.
    dimension: Dimension,
    /// Whether it lies along the dimension's way from the center, rather than back.
    is_positive: bool,
}

impl Side {
    /// The way the side moves outwards on `light`, a unit vector of the world.
    fn outwards(self, light: &AreaLight) -> Vec3 {
        let direction = self.dimension.direction(light);
        if self.is_positive {
            direction
        } else {
            -direction
        }
    }
}

/// The way an area light's height runs, a unit vector of the world: across its width, on its lit side's plane, as
/// the lighting spans it (`AreaLight::half_sides`).
fn height_way(light: &AreaLight) -> Vec3 {
    light.aim().cross(light.right())
}

/// The area light of `entity` and where it stands, read from its saved form, if it holds one and stands somewhere.
fn area(entity: &Selected) -> Option<(Vec3, AreaLight)> {
    let number = |path: &[ValueStep]| entity.number(AreaLight::NAME, path);
    let size = |dimension: Dimension| number(&dimension.path());
    // Only its shape matters here: its color and intensity are left out.
    let light = AreaLight::new(
        Color::WHITE,
        0.0,
        number(&RANGE)?,
        size(Dimension::Width)?,
        size(Dimension::Height)?,
    )
    .aimed(
        number(&AIM_HEADING)?.to_radians(),
        number(&AIM_ELEVATION)?.to_radians(),
    );
    Some((entity.position()?, light))
}

/// Lays out the rectangle and its side knobs of each `selected` area light standing somewhere, in the view of
/// `sight`, into `marks`; a side moving towards the camera has no knob.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        let Some((at, light)) = area(entity) else {
            continue;
        };
        lay_out_panel(at, &light, LIGHT_COLOR, sight, marks);
        for dimension in [Dimension::Width, Dimension::Height] {
            let size = match dimension {
                Dimension::Width => light.width_m,
                Dimension::Height => light.height_m,
            };
            for is_positive in [false, true] {
                let side = Side {
                    number: entity.number,
                    dimension,
                    is_positive,
                };
                let outwards = side.outwards(&light);
                if sight.way(at, outwards).is_none() {
                    continue;
                }
                let knob = sight.to_screen(at + outwards * size / 2.0);
                marks.push(Mark::handle(Handle::Side(side), LIGHT_COLOR).knob(knob));
            }
        }
    }
}

/// Lays out the rectangle of `light`, centered `at`, in `color`, in the view of `sight`, into `marks`: veiled if its
/// lit side faces the camera, its outline, and a line the way its lit side faces.
pub(in crate::scene_view) fn lay_out_panel(
    at: Vec3,
    light: &AreaLight,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let (half_width, half_height) = (
        light.right() * light.width_m / 2.0,
        height_way(light) * light.height_m / 2.0,
    );
    let corners: Vec<_> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .into_iter()
        .map(|(across, along)| sight.to_screen(at + half_width * across + half_height * along))
        .collect();
    if light.aim().dot(sight.forward()) < 0.0 {
        marks.push(Mark::guide(color.gamma_multiply(POOL_OPACITY)).fill(corners.clone()));
    }
    let points_per_meter = sight.points_per_meter();
    let mut panel = Mark::guide(color).loop_through(corners);
    if points_per_meter > 0.0 {
        let facing = at + light.aim() * FACING_LENGTH / points_per_meter;
        panel = panel.segment(sight.to_screen(at), sight.to_screen(facing));
    }
    marks.push(panel);
}

/// The selected area lights sized as the `gesture` moves `side`, in the view of `sight`.
pub(super) fn drag(side: Side, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let grabbed = gesture.grabbed(side.number)?;
    let (at, light) = area(grabbed)?;
    let path = side.dimension.path();
    let was = grabbed.number(AreaLight::NAME, &path)?;
    let outwards = side.outwards(&light);
    let knob = at + outwards * was / 2.0;
    let moved = sight.moved_along(knob, outwards, gesture.from, gesture.to)?;
    let sizing = SideSizing {
        component: AreaLight::NAME,
        path: &path,
        was,
        moved,
    };
    let (after, sized) = gesture.size_by_side(&sizing, sight, |entity| {
        area(entity).map(|(_, light)| side.outwards(&light))
    });
    Some(Dragged {
        after,
        label: format!("{} {sized:.2} m", side.dimension.name()),
    })
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::{entity, fields};

    use super::*;

    /// A window of 1 × 1.5 m `at`, its lit side facing `aim_heading_deg`, along the horizon.
    fn window(number: u32, at: Vec3, aim_heading_deg: f32) -> Selected {
        let value = fields(
            "SavedAreaLight",
            vec![
                ("range_m", 5.0),
                ("width_m", 1.0),
                ("height_m", 1.5),
                ("aim_heading_deg", aim_heading_deg),
                ("aim_elevation_deg", 0.0),
            ],
        );
        entity(number, at, vec![(AreaLight::NAME, value)])
    }

    #[test]
    fn a_window_stands_upright_and_shows_its_lit_side_facing_the_camera() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let (_, light) = area(&window(1, Vec3::ZERO, 90.0)).expect("an area light");
        let height = height_way(&light);
        assert!((height.z.abs() - 1.0).abs() < TOLERANCE, "{height}");
        let veiled = |heading| {
            let (at, light) = area(&window(1, Vec3::ZERO, heading)).expect("an area light");
            let mut marks = Vec::new();
            lay_out_panel(at, &light, LIGHT_COLOR, &sight, &mut marks);
            marks.len() == 2
        };
        let towards_camera = (-sight.forward()).truncate();
        let heading = towards_camera.x.atan2(towards_camera.y).to_degrees();
        assert!(veiled(heading));
        assert!(!veiled(heading + 180.0));
    }

    #[test]
    fn a_side_dragged_out_widens_every_light_and_with_shift_moves_alone() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [
            window(8, Vec3::new(0.0, 0.0, 1.0), 0.0),
            window(9, Vec3::new(4.0, 0.0, 1.0), 90.0),
        ];
        let side = Side {
            number: 8,
            dimension: Dimension::Width,
            is_positive: true,
        };
        // Facing +Y, its width runs along +X: its right side is half a meter that way.
        let knob = Vec3::new(0.5, 0.0, 1.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob + Vec3::X * 0.26),
        };
        let dragged = drag(side, &gesture, &sight).expect("the side shows");
        assert_eq!(dragged.label, "width 1.50 m");
        let width =
            |selected: &Selected| selected.number(AreaLight::NAME, &Dimension::Width.path());
        assert_eq!(width(&dragged.after[1]), Some(1.5));
        assert_eq!(
            dragged.after[0].position(),
            Some(started[0].position().expect("placed"))
        );

        let alone = Gesture {
            modifiers: Modifiers::SHIFT,
            ..gesture
        };
        let dragged = drag(side, &alone, &sight).expect("the side shows");
        assert_eq!(dragged.label, "width 1.30 m");
        let moved = |index: usize| {
            dragged.after[index].position().expect("placed")
                - started[index].position().expect("placed")
        };
        assert!(
            moved(0).distance(Vec3::X * 0.15) < TOLERANCE,
            "{}",
            moved(0)
        );
        // Facing +X, the other one's width runs along -Y.
        assert!(
            moved(1).distance(Vec3::NEG_Y * 0.15) < TOLERANCE,
            "{}",
            moved(1)
        );
    }
}
