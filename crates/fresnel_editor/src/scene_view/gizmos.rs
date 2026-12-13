//! Gizmos: handles drawn over the scene view that change the selected entities by hand. Arrows move them along the
//! world's axes and a square on the ground moves them across it (`translate`), a ring turns them (`rotate`), a
//! circle sizes a point light's range and a dome places the sun (`lights`), knobs on a trigger zone's faces size its
//! box (`trigger`).
//!
//! Each gizmo lays out its marks from the selected entities' saved forms; the handle nearest the pointer is
//! highlighted, and dragging it with the left button changes every selected entity it applies to, each frame, as
//! one gesture of the history (ADR 0067). Handles keep their size on the screen whatever the zoom. While a handle
//! is grabbed, the view selects nothing.

mod lights;
mod marks;
mod rotate;
mod sight;
mod translate;
mod trigger;

use egui::{Align2, Color32, CursorIcon, FontId, Modifiers, Painter, Pos2, Response, Ui, vec2};
use fresnel_app::{Position, Turn};
use fresnel_assets::{SceneComponent, SceneRegistry, SceneValue, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_ecs::World;
use fresnel_physics::Trigger;
use fresnel_render::{AnimatedSprite, DirectionalLight, PointLight};

use crate::history::{ComponentChange, Components, Edit, EditTarget};
use crate::panels::Action;
use crate::saved_values::{number_at, point_of, set_number_at, set_point};
use crate::scene_entities::SceneEntities;
use crate::selection::Selection;
pub(super) use lights::lay_out_reach;
pub(super) use marks::Mark;
use marks::hot_handle;
pub(super) use sight::Sight;
#[cfg(test)]
pub(super) use sight::tests as sight_tests;
pub(super) use trigger::lay_out_box;

/// The components gizmos change.
const CHANGED: [&str; 6] = [
    Position::NAME,
    Turn::NAME,
    AnimatedSprite::NAME,
    Trigger::NAME,
    PointLight::NAME,
    DirectionalLight::NAME,
];
/// The world's axes, X, Y and Z.
pub(in crate::scene_view) const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
/// The axes' names, as labels write them.
const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];
/// The axes' colors, as Blender draws them: X red, Y green, Z blue.
pub(in crate::scene_view) const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(255, 51, 82),
    Color32::from_rgb(139, 220, 0),
    Color32::from_rgb(40, 144, 255),
];
/// The smallest range or size a handle gives, in meters: a zone or a light that still shows.
const SMALLEST_M: f32 = 0.05;
/// Room between the pointer and what a drag shows below it, to its right, in points.
const LABEL_GAP: f32 = 14.0;

/// What a handle changes when dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    /// Moves the selection.
    Move(translate::Movement),
    /// Turns the selection around the gizmos' anchor.
    Rotate,
    /// Sizes the range of the point light of this number, and the other selected lights' by as much.
    Range(u32),
    /// Places the sun of this number, and turns and raises the other selected suns by as much.
    Sun(u32),
    /// Sizes a trigger zone's box through one of its faces.
    Face(trigger::Face),
}

impl Handle {
    /// The component the handle changes first: what the history knows its gestures by.
    fn component(self) -> &'static str {
        match self {
            Self::Move(_) => Position::NAME,
            Self::Rotate => Turn::NAME,
            Self::Range(_) => PointLight::NAME,
            Self::Sun(_) => DirectionalLight::NAME,
            Self::Face(_) => Trigger::NAME,
        }
    }
}

/// One of the selected entities: its number, and those of its components gizmos change, as saved forms.
#[derive(Clone, Debug, PartialEq)]
struct Selected {
    number: u32,
    components: Components,
}

impl Selected {
    /// The saved form of its component `name`, if it holds one.
    fn get(&self, name: &str) -> Option<&SceneValue> {
        self.components
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, value)| value)
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn position(&self) -> Option<Vec3> {
        point_of(self.get(Position::NAME)?)
    }

    /// The number at `path` of its component `name`.
    fn number(&self, name: &str, path: &[ValueStep]) -> Option<f32> {
        // The fields gizmos change are `f32`.
        number_at(self.get(name)?, path).map(|number| number as f32)
    }

    /// Moves it by `offset`, if it stands somewhere.
    fn move_by(&mut self, offset: Vec3) {
        if let Some((_, value)) = self
            .components
            .iter_mut()
            .find(|(held, _)| *held == Position::NAME)
            && let Some(point) = point_of(value)
        {
            set_point(value, point + offset);
        }
    }

    /// Sets the number at `path` of its component `name`, if it holds one.
    fn set_number(&mut self, name: &str, path: &[ValueStep], new: f32) {
        if let Some((_, value)) = self.components.iter_mut().find(|(held, _)| *held == name) {
            set_number_at(value, path, f64::from(new));
        }
    }
}

/// A drag going on, as a gizmo follows it.
struct Gesture<'a> {
    /// The selected entities when the drag started.
    started: &'a [Selected],
    /// Where the gizmos stood when it started.
    pivot: Option<Vec3>,
    /// Where the pointer was pressed, and where it is, in points.
    from: Pos2,
    to: Pos2,
    /// The keys held: Shift sizes a trigger zone by one face.
    modifiers: Modifiers,
}

impl Gesture<'_> {
    /// The entity of `number`, as it was when the drag started.
    fn grabbed(&self, number: u32) -> Option<&Selected> {
        self.started.iter().find(|entity| entity.number == number)
    }

    /// The entities as they started, each changed by `change`.
    fn changed(&self, mut change: impl FnMut(&mut Selected)) -> Vec<Selected> {
        let mut after = self.started.to_vec();
        after.iter_mut().for_each(&mut change);
        after
    }

    /// The entities as they started, the number at `path` of their component `name` grown by `growth`, never
    /// below [`SMALLEST_M`]: what the grabbed one gained, the others gain.
    fn grow(&self, name: &str, path: &[ValueStep], growth: f32) -> Vec<Selected> {
        self.changed(|entity| {
            if let Some(size) = entity.number(name, path) {
                entity.set_number(name, path, (size + growth).max(SMALLEST_M));
            }
        })
    }
}

/// What a drag made of the selected entities: their components, and what it shows beside the pointer.
struct Dragged {
    after: Vec<Selected>,
    label: String,
}

/// A handle being dragged.
#[derive(Debug)]
struct Drag {
    handle: Handle,
    /// The selected entities when it was grabbed.
    started: Vec<Selected>,
    /// Where the gizmos stood when it was grabbed.
    pivot: Option<Vec3>,
    /// Where the pointer grabbed it, in points.
    from: Pos2,
}

impl Drag {
    /// What dragging the handle to `to`, in points, `modifiers` held, in the view of `sight`, makes of the
    /// selection.
    fn follow(&self, to: Pos2, modifiers: Modifiers, sight: &Sight<'_>) -> Option<Dragged> {
        let gesture = Gesture {
            started: &self.started,
            pivot: self.pivot,
            from: self.from,
            to,
            modifiers,
        };
        match self.handle {
            Handle::Move(movement) => translate::drag(movement, &gesture, sight),
            Handle::Rotate => rotate::drag(&gesture, sight),
            Handle::Range(number) => lights::drag_range(number, &gesture, sight),
            Handle::Sun(number) => lights::drag_sun(number, &gesture, sight),
            Handle::Face(face) => trigger::drag(face, &gesture, sight),
        }
    }

    /// What its edits change: one gesture until the pointer is released.
    fn target(&self) -> EditTarget {
        EditTarget {
            numbers: self.started.iter().map(|entity| entity.number).collect(),
            component: self.handle.component(),
            path: Vec::new(),
        }
    }
}

/// The gizmos of the selection, as laid out this frame, and the drag going on.
#[derive(Debug, Default)]
pub(super) struct Gizmos {
    /// Kept from frame to frame, cleared each frame.
    marks: Vec<Mark>,
    /// The handle under the pointer, or dragged.
    hot: Option<Handle>,
    drag: Option<Drag>,
    /// What the drag shows, and where.
    label: Option<(Pos2, String)>,
}

impl Gizmos {
    /// Lays out the gizmos of the `selection` of the `entities` of `world`, in the view of `sight`, and follows the
    /// developer grabbing their handles in the view's `response`, the edits added to `actions`. Returns whether the
    /// gizmos hold the pointer: the view selects nothing with it then.
    pub(super) fn update(
        &mut self,
        ui: &Ui,
        response: &Response,
        (world, entities): (&World, &SceneEntities),
        selection: &Selection,
        sight: &Sight<'_>,
        actions: &mut Vec<Action>,
    ) -> bool {
        self.marks.clear();
        self.hot = None;
        self.label = None;
        let selected = world
            .resource::<SceneRegistry>()
            .map(|registry| read(world, registry, entities, selection))
            .unwrap_or_default();
        let anchor = anchor(&selected);
        translate::lay_out(anchor, sight, &mut self.marks);
        rotate::lay_out(&selected, anchor, sight, &mut self.marks);
        lights::lay_out(&selected, sight, &mut self.marks);
        trigger::lay_out(&selected, sight, &mut self.marks);
        let (is_pressed, is_down, pointer, modifiers) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.primary_pressed(),
                pointer.primary_down(),
                pointer.latest_pos(),
                input.modifiers,
            )
        });
        if let Some(drag) = &self.drag {
            if !is_down {
                self.drag = None;
                return true;
            }
            self.hot = Some(drag.handle);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if let Some(to) = pointer
                && let Some(dragged) = drag.follow(to, modifiers, sight)
            {
                actions.push(Action::Edit(edit(&dragged.after, &selected, drag.target())));
                self.label = Some((to, dragged.label));
            }
            return true;
        }
        self.hot = response
            .hover_pos()
            .and_then(|point| hot_handle(&self.marks, point));
        let (Some(handle), Some(from)) = (self.hot, pointer) else {
            return false;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
        if is_pressed {
            self.drag = Some(Drag {
                handle,
                started: selected,
                pivot: anchor,
                from,
            });
        }
        is_pressed
    }

    /// Paints the gizmos laid out with `painter`, their handles over their guides, the handle under the pointer
    /// highlighted, and what the drag shows.
    pub(super) fn paint(&self, painter: &Painter) {
        // Guides first (a zone's veil, a light's pool), handles over them all, in the order the pointer finds them.
        let (guides, handles) = (
            self.marks.iter().filter(|mark| mark.handle.is_none()),
            self.marks.iter().filter(|mark| mark.handle.is_some()),
        );
        for mark in guides.chain(handles) {
            mark.paint(painter, mark.handle.is_some() && mark.handle == self.hot);
        }
        if let Some((at, label)) = &self.label {
            painter.text(
                *at + vec2(LABEL_GAP, LABEL_GAP),
                Align2::LEFT_TOP,
                label,
                FontId::default(),
                Color32::WHITE,
            );
        }
    }
}

/// The entities of `selection`, of the `entities` of `world`, with the components gizmos change read through
/// `registry`.
fn read(
    world: &World,
    registry: &SceneRegistry,
    entities: &SceneEntities,
    selection: &Selection,
) -> Vec<Selected> {
    selection
        .numbers()
        .filter_map(|number| {
            let entity = entities.entity(number)?;
            let components = CHANGED
                .iter()
                .filter_map(|&name| Some((name, registry.value(world, entity, name)?.ok()?)))
                .collect();
            Some(Selected { number, components })
        })
        .collect()
}

/// Where the gizmos stand: the position of the selected entity nearest the selection's middle (the first in number
/// among equals), so that the pieces of a selection standing on cells' centers turn around one and stay on cells.
fn anchor(selected: &[Selected]) -> Option<Vec3> {
    let positions: Vec<Vec3> = selected.iter().filter_map(Selected::position).collect();
    if positions.is_empty() {
        return None;
    }
    let middle = positions.iter().sum::<Vec3>() / positions.len() as f32;
    positions.into_iter().min_by(|a, b| {
        a.distance_squared(middle)
            .total_cmp(&b.distance_squared(middle))
    })
}

/// The edit giving the entities their components `after`, from what they are `now`: one step of `target`'s
/// gesture.
fn edit(after: &[Selected], now: &[Selected], target: EditTarget) -> Edit {
    let changes = after
        .iter()
        .filter_map(|entity| {
            let current = now.iter().find(|other| other.number == entity.number)?;
            Some((entity, current))
        })
        .flat_map(|(entity, current)| {
            entity
                .components
                .iter()
                .filter_map(move |(component, value)| {
                    let before = current.get(component)?;
                    (before != value).then(|| ComponentChange {
                        number: entity.number,
                        component,
                        before: Some(before.clone()),
                        after: Some(value.clone()),
                    })
                })
        })
        .collect();
    Edit::components(changes, Some(target))
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, Shape};

    use super::*;

    pub(super) fn vec3(point: Vec3) -> SceneValue {
        let number = |value| SceneValue::Number(Number::F32(value));
        SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![number(point.x), number(point.y), number(point.z)]),
        }
    }

    /// An entity standing at `at`, holding `others` too.
    pub(super) fn entity(number: u32, at: Vec3, others: Components) -> Selected {
        let mut components = vec![(Position::NAME, vec3(at))];
        components.extend(others);
        Selected { number, components }
    }

    #[test]
    fn gizmos_stand_on_the_entity_nearest_the_selection_s_middle() {
        let row = [0.0, 1.0, 2.0, 3.0].map(|x| entity(x as u32, Vec3::new(x, 0.0, 0.0), vec![]));
        assert_eq!(
            anchor(&row),
            Some(Vec3::new(1.0, 0.0, 0.0)),
            "the first of two"
        );
        assert_eq!(anchor(&row[..3]), Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(anchor(&[]), None);
    }

    #[test]
    fn an_edit_changes_what_differs_from_now() {
        let started = [entity(3, Vec3::ZERO, vec![]), entity(7, Vec3::X, vec![])];
        let now = [entity(3, Vec3::Y, vec![]), entity(7, Vec3::X, vec![])];
        let target = EditTarget {
            numbers: vec![3, 7],
            component: Position::NAME,
            path: Vec::new(),
        };
        let made = edit(&started, &now, target.clone());
        assert_eq!(
            made.changes,
            [ComponentChange {
                number: 3,
                component: Position::NAME,
                before: Some(vec3(Vec3::Y)),
                after: Some(vec3(Vec3::ZERO)),
            }]
        );
        assert_eq!(made.target, Some(target), "one gesture");
    }

    #[test]
    fn growing_gives_every_entity_the_same_growth_down_to_the_smallest_size() {
        let range = [ValueStep::Field("range_m")];
        let light = |number, range_m: f32| {
            let value = SceneValue::Struct {
                name: "SavedPointLight",
                shape: Shape::Fields(vec![("range_m", SceneValue::Number(Number::F32(range_m)))]),
            };
            entity(number, Vec3::ZERO, vec![(PointLight::NAME, value)])
        };
        let started = [light(1, 2.0), light(2, 0.5)];
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: Pos2::ZERO,
            to: Pos2::ZERO,
        };
        let grown = gesture.grow(PointLight::NAME, &range, -1.0);
        assert_eq!(grown[0].number(PointLight::NAME, &range), Some(1.0));
        assert_eq!(grown[1].number(PointLight::NAME, &range), Some(SMALLEST_M));
    }
}
