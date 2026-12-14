//! What balls roll with: the ball's settings and the values of the static world's surfaces, kept in step with
//! their files and with the world.

use fresnel_assets::{SurfaceValues, Surfaces};
use fresnel_core::error;
use fresnel_ecs::Resource;

use crate::{BallSettings, StaticWorld, SurfaceId};

/// The ball's settings and the values of each surface of the static world, a resource: what
/// [`Ball::advance`](crate::Ball::advance) rolls a ball with.
///
/// [`add_balls`](crate::add_balls) keeps it in step with the game's files, `physics/ball.ron` and
/// `physics/surfaces.ron`, reloaded while the game runs, and with the static world, baked again when a piece
/// changes. Until both files and the collision of every piece of the world are loaded it is not ready, and balls
/// wait where they are: a ball spawned with its level starts on the level, however long it takes to load.
///
/// A surface of the world that the game does not list (its file changed after the models were exported) rolls
/// like the first surface the game lists, with an error logged naming it.
#[derive(Debug, Default)]
pub struct BallTuning {
    settings: Option<BallSettings>,
    /// Whether no piece of the world still waits for its collision to load.
    is_world_loaded: bool,
    /// The values of each of the world's surfaces, by [`SurfaceId`]: `None` for a surface the game does not list.
    surfaces: Vec<Option<SurfaceValues>>,
    /// What a surface the game does not list rolls with: the first it lists; `None` until its surfaces are loaded.
    fallback: Option<SurfaceValues>,
    /// The values being worked out, kept between updates so that an update allocates nothing.
    next: Vec<Option<SurfaceValues>>,
}

impl Resource for BallTuning {}

impl BallTuning {
    /// The tuning of balls of `settings`, rolling on `world`, made of the game's `surfaces`: ready at once.
    #[must_use]
    pub fn new(settings: BallSettings, surfaces: &Surfaces, world: &StaticWorld) -> Self {
        let mut tuning = Self::default();
        tuning.update(Some(&settings), Some(surfaces), world, true);
        tuning
    }

    /// The ball's settings, once loaded.
    #[must_use]
    pub fn settings(&self) -> Option<&BallSettings> {
        self.settings.as_ref()
    }

    /// Whether balls can roll: the ball's settings, the game's surfaces and the collision of every piece of the
    /// world are loaded.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.settings.is_some() && self.fallback.is_some() && self.is_world_loaded
    }

    /// The values of `surface`, one of the static world's, once the game's surfaces are loaded.
    pub(crate) fn surface(&self, surface: SurfaceId) -> Option<SurfaceValues> {
        self.surfaces
            .get(surface.index())
            .copied()
            .flatten()
            .or(self.fallback)
    }

    /// Takes `settings` and the values of `surfaces` for each of `world`'s, when they are loaded, and whether
    /// every piece of `world` has its collision loaded (`is_world_loaded`); logs an error for each surface of the
    /// world the game does not list, when that changes.
    pub(crate) fn update(
        &mut self,
        settings: Option<&BallSettings>,
        surfaces: Option<&Surfaces>,
        world: &StaticWorld,
        is_world_loaded: bool,
    ) {
        self.settings = settings.copied();
        self.is_world_loaded = is_world_loaded;
        let Some(surfaces) = surfaces else {
            self.fallback = None;
            return;
        };
        self.fallback = surfaces
            .names()
            .first()
            .and_then(|first| surfaces.values(first));
        self.next.clear();
        self.next.extend(
            world
                .surface_names()
                .iter()
                .map(|name| surfaces.values(name)),
        );
        if self.next == self.surfaces {
            return;
        }
        std::mem::swap(&mut self.next, &mut self.surfaces);
        for (name, values) in world.surface_names().iter().zip(&self.surfaces) {
            if values.is_none() {
                error!(
                    "surface `{name}` of the static world is not among the game's surfaces: the ball rolls on it as on `{}`",
                    surfaces.names().first().map_or("", String::as_str)
                );
            }
        }
    }
}
