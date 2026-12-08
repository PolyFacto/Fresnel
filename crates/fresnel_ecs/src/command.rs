//! Deferred commands: changes to the world's structure that systems record while they run, applied once the
//! systems that could be reading the world are done.

use crate::bundle::Bundle;
use crate::component::Component;
use crate::entity::Entity;
use crate::world::World;

/// A change to apply to the world.
enum Command {
    /// The most frequent command, stored without allocation.
    Despawn(Entity),
    /// Any other change.
    Apply(Box<dyn FnOnce(&mut World) + Send>),
}

/// The commands one system recorded, in recording order.
///
/// `pub` only because it is the state of the [`Commands`] system parameter, in its sealed traits: its module is
/// private, so it cannot be named outside the crate.
#[derive(Default)]
pub struct CommandQueue {
    commands: Vec<Command>,
}

impl CommandQueue {
    /// Applies the commands in recording order, and empties the queue (keeping its memory for the next run).
    pub(crate) fn apply(&mut self, world: &mut World) {
        for command in self.commands.drain(..) {
            match command {
                Command::Despawn(entity) => {
                    // An entity despawned meanwhile, by another command, needs nothing more.
                    let _ = world.despawn(entity);
                }
                Command::Apply(change) => change(world),
            }
        }
    }
}

/// Records changes to the world's structure (spawning, despawning, inserting and removing components) while a
/// system runs, to apply them once the systems of its stage are done.
///
/// While systems run, other systems may be reading the tables these changes would move: the changes wait for the
/// end of the [stage](crate::Schedule::add_stage). They are then applied system by system, in the order the
/// stage runs its systems, and in recording order within a system: the result never depends on which thread
/// ran what.
///
/// A command on an entity that is no longer alive when it is applied (despawned by an earlier command, for
/// instance) does nothing.
///
/// ```
/// use fresnel_ecs::{Commands, Component, Entity, Query};
///
/// struct Health(i32);
/// impl Component for Health {}
///
/// fn remove_the_dead(dead: Query<(Entity, &Health)>, mut commands: Commands) {
///     for (entity, health) in dead.iter() {
///         if health.0 <= 0 {
///             commands.despawn(entity);
///         }
///     }
/// }
/// ```
pub struct Commands<'w> {
    queue: &'w mut CommandQueue,
}

impl<'w> Commands<'w> {
    pub(crate) fn new(queue: &'w mut CommandQueue) -> Self {
        Self { queue }
    }

    /// Spawns an entity with the components of `bundle`.
    ///
    /// The entity's handle only exists once the command is applied; code that needs it records a command with
    /// [`Commands::add`], which spawns the entity and uses its handle there.
    ///
    /// Applying the command panics if `bundle` holds the same component type twice (see [`World::spawn`]).
    pub fn spawn<B: Bundle>(&mut self, bundle: B) {
        self.add(move |world| {
            world.spawn(bundle);
        });
    }

    /// Despawns `entity` (see [`World::despawn`]).
    pub fn despawn(&mut self, entity: Entity) {
        self.queue.commands.push(Command::Despawn(entity));
    }

    /// Adds `component` to `entity`, or replaces the one it has (see [`World::insert`]).
    pub fn insert<C: Component>(&mut self, entity: Entity, component: C) {
        self.add(move |world| {
            // An entity despawned meanwhile needs nothing more; a replaced value is dropped.
            let _ = world.insert(entity, component);
        });
    }

    /// Takes `C` away from `entity` and drops it, if the entity has one (see [`World::remove`]).
    pub fn remove<C: Component>(&mut self, entity: Entity) {
        self.add(move |world| {
            // An entity despawned meanwhile needs nothing more; the removed value is dropped.
            let _ = world.remove::<C>(entity);
        });
    }

    /// Records any change to the world, applied as the other commands are.
    ///
    /// ```
    /// use fresnel_ecs::{Commands, Component, Entity};
    ///
    /// struct Projectile;
    /// impl Component for Projectile {}
    /// struct LastShot(Option<Entity>);
    /// impl Component for LastShot {}
    ///
    /// fn shoot(gun: Entity, mut commands: Commands) {
    ///     commands.add(move |world| {
    ///         let projectile = world.spawn((Projectile,));
    ///         if let Some(last_shot) = world.get_mut::<LastShot>(gun) {
    ///             last_shot.0 = Some(projectile);
    ///         }
    ///     });
    /// }
    /// ```
    pub fn add(&mut self, change: impl FnOnce(&mut World) + Send + 'static) {
        self.queue.commands.push(Command::Apply(Box::new(change)));
    }
}
