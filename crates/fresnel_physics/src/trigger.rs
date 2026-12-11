//! Trigger zones: boxes of the world that report balls entering and leaving them (ADR 0060).

use fresnel_app::Position;
use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Component, Entity, Query, ResMut, Resource};
use fresnel_script::{ComponentDescription, ScriptComponent};
use serde::{Deserialize, Serialize};

use crate::Ball;

/// Half of a whole: a box's half size from its full size.
const HALF: f32 = 0.5;

/// A trigger zone, a component: a box centered on the entity's `Position`, its edges along the world's axes,
/// that reports each ball whose center enters or leaves it ([`TriggerEvents`]); it stops nothing. A hole's cup, a
/// zone lighting torches, a checkpoint.
///
/// Written in scene files with its size: `Trigger: (size_m: (2.0, 1.0, 0.5))`. Scripts read and write its
/// `size_m` (`Trigger[zone].size_m`).
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    /// Its size along x, y and z, in meters.
    pub size_m: Vec3,
    /// The balls inside it at the last tick, sorted.
    inside: Vec<Entity>,
}

impl Component for Trigger {}

impl Trigger {
    /// A zone of `size_m` along x, y and z, in meters, with no ball inside yet.
    #[must_use]
    pub fn new(size_m: Vec3) -> Self {
        Self {
            size_m,
            inside: Vec::new(),
        }
    }

    /// Whether a point is inside the zone centered on `center`, its faces included.
    #[must_use]
    pub fn contains(&self, center: Vec3, point: Vec3) -> bool {
        let half = self.size_m * HALF;
        let offset = point - center;
        offset.x.abs() <= half.x && offset.y.abs() <= half.y && offset.z.abs() <= half.z
    }
}

/// Whether a ball entered or left a trigger zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crossing {
    /// The ball's center was outside the zone at the previous tick, or the zone or the ball did not exist yet.
    Entered,
    /// The ball's center was inside the zone at the previous tick.
    Left,
}

/// A ball crossing a trigger zone's boundary during a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerEvent {
    /// The zone's entity.
    pub trigger: Entity,
    /// The ball's: it may no longer exist when it left the zone by being despawned.
    pub ball: Entity,
    /// Whether it entered or left.
    pub crossing: Crossing,
}

/// The balls entering and leaving trigger zones during the running tick, a resource, sorted by zone, then ball,
/// then entering before leaving: the same order on every machine. The next tick replaces them.
#[derive(Debug, Default)]
pub struct TriggerEvents {
    events: Vec<TriggerEvent>,
}

impl Resource for TriggerEvents {}

impl TriggerEvents {
    /// The events of the running tick, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &TriggerEvent> {
        self.events.iter()
    }
}

/// A [`Trigger`] as scene files write it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedTrigger {
    size_m: Vec3,
}

impl SceneComponent for Trigger {
    const NAME: &'static str = "Trigger";
    type Saved = SavedTrigger;

    fn from_saved(saved: SavedTrigger, _context: &mut SceneLoadContext<'_>) -> Self {
        Self::new(saved.size_m)
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedTrigger, SaveProblem> {
        Ok(SavedTrigger {
            size_m: self.size_m,
        })
    }
}

impl ScriptComponent for Trigger {
    const NAME: &'static str = "Trigger";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "size_m",
                |trigger| trigger.size_m,
                |trigger, size_m| trigger.size_m = size_m,
            )
            .constructed_by(|| Self::new(Vec3::ZERO));
    }
}

/// Finds the balls entering and leaving each trigger zone during the tick: every ball against every zone, few of
/// both in a game of balls.
pub(crate) fn cross_triggers(
    mut events: ResMut<TriggerEvents>,
    balls: Query<(Entity, &Ball, &Position)>,
    mut triggers: Query<(Entity, &mut Trigger, &Position)>,
) {
    let events = &mut events.events;
    events.clear();
    let mut inside = Vec::new();
    for (trigger, zone, center) in triggers.iter_mut() {
        inside.clear();
        inside.extend(
            balls
                .iter()
                .filter(|(_, _, ball)| zone.contains(center.current, ball.current))
                .map(|(ball, _, _)| ball),
        );
        inside.sort_unstable();
        let crossing = |ball, crossing| TriggerEvent {
            trigger,
            ball,
            crossing,
        };
        events.extend(
            inside
                .iter()
                .filter(|ball| zone.inside.binary_search(ball).is_err())
                .map(|&ball| crossing(ball, Crossing::Entered)),
        );
        events.extend(
            zone.inside
                .iter()
                .filter(|ball| inside.binary_search(ball).is_err())
                .map(|&ball| crossing(ball, Crossing::Left)),
        );
        std::mem::swap(&mut zone.inside, &mut inside);
    }
    events.sort_unstable_by_key(|event| {
        (event.trigger, event.ball, event.crossing == Crossing::Left)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_holds_the_points_of_its_box_faces_included() {
        let zone = Trigger::new(Vec3::new(2.0, 1.0, 0.5));
        let center = Vec3::new(10.0, 0.0, 0.0);
        assert!(zone.contains(center, center));
        assert!(zone.contains(center, Vec3::new(11.0, 0.5, 0.25)));
        assert!(!zone.contains(center, Vec3::new(11.1, 0.0, 0.0)));
        assert!(!zone.contains(center, Vec3::new(10.0, 0.0, 0.3)));
    }
}
