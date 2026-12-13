//! Where entities stand in the world, and where they stood at the previous tick: what the presentation needs to
//! draw them moving smoothly between two ticks.

use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Component, Entity, Query, World};
use fresnel_jobs::JobSystem;

use crate::FrameTime;

/// Positions per batch of the parallel copy at the start of each tick: copying one takes a few nanoseconds, so
/// a batch is a few microseconds of work.
const TRACK_BATCH_LEN: usize = 4_096;

/// Where an entity stands in the world, in meters (X and Y on the ground, Z up), a component the simulation
/// writes.
///
/// It also keeps where the entity stood when the tick began, which the app records before each tick: the
/// presentation draws the entity at [`interpolated`](Self::interpolated), between the two, so that it moves
/// smoothly at any frame rate (`docs/architecture/app.md`).
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
///
/// let mut position = Position::new(Vec3::ZERO);
/// position.current += Vec3::X; // a tick of movement
/// assert_eq!(position.interpolated(0.25), Vec3::new(0.25, 0.0, 0.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    /// Where the entity stands, in meters: the simulation reads and moves it.
    pub current: Vec3,
    /// Where the entity stood when the tick began, set by the app.
    previous: Vec3,
}

impl Component for Position {}

/// Written in scene files as the point where the entity stands, in meters: `Position: (2.0, 3.0, 0.0)`.
impl SceneComponent for Position {
    const NAME: &'static str = "Position";
    type Saved = Vec3;

    fn from_saved(saved: Vec3, _: &mut SceneLoadContext<'_>) -> Self {
        Self::new(saved)
    }

    fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<Vec3, SaveProblem> {
        Ok(self.current)
    }
}

impl Position {
    /// An entity standing at `point`, in meters, as if it had been there since the previous tick: it appears
    /// there, without sliding in from elsewhere.
    #[must_use]
    pub const fn new(point: Vec3) -> Self {
        Self {
            current: point,
            previous: point,
        }
    }

    /// Where the entity stood when the tick began, in meters.
    #[must_use]
    pub fn previous(&self) -> Vec3 {
        self.previous
    }

    /// Moves the entity to `point` at once: it is drawn there from the next frame, without sliding from where
    /// it was. For a teleport, a respawn; setting [`current`](Self::current) instead draws the move as smooth
    /// motion over a tick.
    pub fn teleport(&mut self, point: Vec3) {
        *self = Self::new(point);
    }

    /// Where to draw the entity at `interpolation` of the way from the previous tick to the current one (the
    /// [`FrameTime::interpolation`](crate::FrameTime::interpolation) of the frame), in meters.
    #[must_use]
    pub fn interpolated(&self, interpolation: f32) -> Vec3 {
        // Not `Vec3::lerp`, which blends both ends and lets an entity that stands still waver by rounding errors.
        self.previous + (self.current - self.previous) * interpolation
    }
}

/// Where `entity` is drawn in this frame, between the two last ticks ([`Position::interpolated`] at the
/// [`FrameTime`]'s interpolation, or where it stands without one): where the sounds following it are heard from,
/// where the volumes are weighed when it is their reference. `None` if it has no `Position`.
#[must_use]
pub fn drawn_position(world: &World, entity: Entity) -> Option<Vec3> {
    let position = world.get::<Position>(entity)?;
    Some(match world.resource::<FrameTime>() {
        Some(frame) => position.interpolated(frame.interpolation()),
        None => position.current,
    })
}

/// Records where every entity stands as where it stood when the tick began, in parallel on `jobs`: the system
/// of the simulation's first stage, before the game's.
pub(crate) fn track_positions(mut positions: Query<&mut Position>, jobs: &JobSystem) {
    positions.par_for_each_mut(jobs, TRACK_BATCH_LEN, |position| {
        position.previous = position.current;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_position_has_not_moved() {
        let position = Position::new(Vec3::ONE);
        assert_eq!(position.previous(), Vec3::ONE);
        assert_eq!(position.interpolated(0.7), Vec3::ONE);
    }

    #[test]
    fn interpolation_goes_from_the_previous_tick_to_the_current_one() {
        let mut position = Position::new(Vec3::ZERO);
        position.current = Vec3::new(4.0, -2.0, 1.0);
        assert_eq!(position.interpolated(0.0), Vec3::ZERO);
        assert_eq!(position.interpolated(0.5), Vec3::new(2.0, -1.0, 0.5));
    }

    #[test]
    fn a_teleport_does_not_slide() {
        let mut position = Position::new(Vec3::ZERO);
        position.teleport(Vec3::splat(9.0));
        assert_eq!(position.interpolated(0.1), Vec3::splat(9.0));
    }
}
