//! The height handle: in isometric, a point of the screen is a whole line in depth, so the cursor sets where
//! things stand on the ground, and this handle, a stem standing over the selection, their height. Dragged up or
//! down, it raises or lowers every selected entity by the same height, by the grid's steps of heights when it snaps.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use fresnel_app::Position;
use fresnel_assets::{SceneComponent, SceneRegistry, SceneValue, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_ecs::World;

use super::ViewPlace;
use super::grid::Grid;
use crate::group::{point_of, set_point};
use crate::history::{ComponentChange, Edit, EditTarget};
use crate::panels::Action;
use crate::scene_entities::SceneEntities;
use crate::selection::Selection;

/// The stem's length above the selection, in points.
const STEM_LENGTH: f32 = 48.0;
/// The knob's radius at the stem's top, in points.
const KNOB_RADIUS: f32 = 6.0;
/// How far from the stem the pointer grabs it, in points.
const GRAB_REACH: f32 = 8.0;
/// The stem's width, in points; wider while the pointer is over it.
const STEM_WIDTH: f32 = 2.0;
const HOVERED_STEM_WIDTH: f32 = 3.0;
/// Where egui knows the handle by.
const HANDLE_ID: &str = "editor.height_handle";
/// Where the height of a position lies in its saved form: `(x, y, z)`.
const HEIGHT: [ValueStep; 1] = [ValueStep::Element(2)];
/// Room between the knob and the height shown beside it while dragging, in points.
const LABEL_GAP: f32 = 2.0 * KNOB_RADIUS;

/// The handle, and the drag going on.
#[derive(Debug, Default)]
pub(super) struct HeightHandle {
    /// The selected entities' positions when the drag started, by number.
    started: Option<Vec<(u32, SceneValue)>>,
}

impl HeightHandle {
    /// Shows the handle over the selected entities of `selection` that have a position, of the `entities` of
    /// `world`, in the view at `place`; asks for their height to change as it is dragged, by `grid`'s steps.
    pub(super) fn show(
        &mut self,
        ui: &Ui,
        (world, entities): (&World, &SceneEntities),
        selection: &Selection,
        (grid, place): (&Grid, ViewPlace<'_>),
        actions: &mut Vec<Action>,
    ) {
        let Some(registry) = world.resource::<SceneRegistry>() else {
            return;
        };
        let positions: Vec<(u32, SceneValue)> = selection
            .numbers()
            .filter_map(|number| {
                let value = registry.value(world, entities.entity(number)?, Position::NAME)?;
                Some((number, value.ok()?))
            })
            .collect();
        let points: Vec<Vec3> = positions
            .iter()
            .filter_map(|(_, value)| point_of(value))
            .collect();
        if points.is_empty() {
            self.started = None;
            return;
        }
        let anchor = points.iter().sum::<Vec3>() / points.len() as f32;
        let (view, rect, pixels_per_point) = place;
        let to_screen = |point: Vec3| -> Pos2 {
            let pixel = view.world_to_screen(point) / pixels_per_point;
            rect.min + vec2(pixel.x, pixel.y)
        };
        let base = to_screen(anchor);
        let top = base - vec2(0.0, STEM_LENGTH);
        let grab = Rect::from_min_max(
            pos2(base.x - GRAB_REACH, top.y - GRAB_REACH),
            pos2(base.x + GRAB_REACH, base.y),
        );
        let response = ui.interact(grab, Id::unique(HANDLE_ID), Sense::drag());
        let color = ui.visuals().selection.bg_fill;
        let width = if response.hovered() || response.dragged() {
            HOVERED_STEM_WIDTH
        } else {
            STEM_WIDTH
        };
        let painter = ui.painter_at(rect);
        painter.line_segment([base, top], Stroke::new(width, color));
        painter.circle_filled(top, KNOB_RADIUS, color);
        if response.drag_started() {
            self.started = Some(positions.clone());
        }
        if !response.dragged() {
            self.started = None;
            return;
        }
        let (Some(started), Some(origin), Some(now)) = (
            &self.started,
            ui.input(|input| input.pointer.press_origin()),
            response.interact_pointer_pos(),
        ) else {
            return;
        };
        // Points the screen rises per meter of height, at the selection.
        let points_per_meter = (base - to_screen(anchor + Vec3::Z)).y;
        if points_per_meter <= 0.0 {
            return;
        }
        let rise = grid.snap_height((origin.y - now.y) / points_per_meter);
        painter.text(
            top + vec2(LABEL_GAP, 0.0),
            Align2::LEFT_CENTER,
            format!("{rise:+.2} m"),
            FontId::default(),
            Color32::WHITE,
        );
        actions.push(Action::Edit(raise(started, &positions, rise)));
    }
}

/// The edit raising the entities whose positions were `started` by `rise` meters from there, their positions now
/// being `current`: one gesture.
fn raise(started: &[(u32, SceneValue)], current: &[(u32, SceneValue)], rise: f32) -> Edit {
    let changes = started
        .iter()
        .filter_map(|(number, start)| {
            let before = current.iter().find(|(other, _)| other == number)?.1.clone();
            let mut after = start.clone();
            set_point(&mut after, point_of(start)? + Vec3::Z * rise);
            (after != before).then_some(ComponentChange {
                number: *number,
                component: Position::NAME,
                before: Some(before),
                after: Some(after),
            })
        })
        .collect();
    let target = EditTarget {
        numbers: started.iter().map(|(number, _)| *number).collect(),
        component: Position::NAME,
        path: HEIGHT.to_vec(),
    };
    Edit::components(changes, Some(target))
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, Shape};

    use super::*;

    fn point(x: f32, z: f32) -> SceneValue {
        let number = |value| SceneValue::Number(Number::F32(value));
        SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![number(x), number(0.0), number(z)]),
        }
    }

    #[test]
    fn a_drag_raises_each_entity_from_where_it_started() {
        let started = [(3, point(1.0, 0.0)), (7, point(2.0, 0.5))];
        let current = [(3, point(1.0, 0.125)), (7, point(2.0, 0.625))];
        let edit = raise(&started, &current, 0.25);
        assert_eq!(
            edit.changes,
            [
                ComponentChange {
                    number: 3,
                    component: Position::NAME,
                    before: Some(point(1.0, 0.125)),
                    after: Some(point(1.0, 0.25)),
                },
                ComponentChange {
                    number: 7,
                    component: Position::NAME,
                    before: Some(point(2.0, 0.625)),
                    after: Some(point(2.0, 0.75)),
                },
            ]
        );
        assert!(edit.target.is_some(), "one gesture");
        assert!(
            raise(&started, &started, 0.0).changes.is_empty(),
            "already there"
        );
    }
}
