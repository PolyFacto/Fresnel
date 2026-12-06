//! The simulation of the emitters, once per frame, and the particles it gives the renderer.

use std::time::Duration;

use fresnel_jobs::JobSystem;
use fresnel_math::IsoProjection;
use fresnel_render::Particles;

use crate::Emitter;
use crate::live::PARTICLES_PER_JOB;

/// Simulates the particles of each emitter, `delta` after the previous call, then writes them to
/// `particles` for the renderer to draw.
///
/// 1. Each emitter ages its particles, removes those whose life is over, moves and turns the
///    others, then emits the new ones, of its rate and its bursts: one job of `jobs` per emitter,
///    which splits its particles into jobs of their own when there are many. When the emitters
///    hold few particles in all, fewer than a job is worth, they are simulated on the calling
///    thread instead.
/// 2. `particles` is cleared, then given one group per emitter that has live particles, at the
///    position of the emitter: the emitters without particles give none.
/// 3. Each emitter writes its particles to its group, their size and colour following their
///    age, on jobs as in step 1. The particles blended by their opacity are written from the
///    back to the front, by the depth of `projection`.
///
/// `emitters` is anything that gives each emitter mutably when iterated through `&mut`, such as
/// a `Query<&mut Emitter>` of a system, or a slice of emitters. It is iterated three times, and
/// must give the emitters in the same order each time, as a query of a world that does not change
/// does.
///
/// Called once per frame, by a system of the frame schedule that runs after the systems of the
/// game, by the time of the frame, and takes the emitters, the
/// [`Particles`](fresnel_render::Particles) and [`Jobs`](fresnel_ecs::Jobs). Allocates only when
/// an emitter or the particles of a frame grow beyond the most they ever held.
///
/// # Panics
///
/// Panics if the last iteration of `emitters` gives more emitters with particles than the one
/// before. Resumes the panic of a job, if one panicked. Iterating `emitters` in another order
/// each time panics or draws particles of the wrong emitters: a query does not.
pub fn simulate_particles<E>(
    emitters: &mut E,
    particles: &mut Particles,
    jobs: &JobSystem,
    projection: &IsoProjection,
    delta: Duration,
) where
    E: ?Sized,
    for<'e> &'e mut E: IntoIterator<Item = &'e mut Emitter>,
{
    fresnel_profile::zone!("simulate particles");
    // Few particles in all are not worth waking the workers for: they stay on this thread, itself
    // a job when a schedule runs the system.
    let pending: usize = (&mut *emitters)
        .into_iter()
        .map(|emitter| emitter.pending())
        .sum();
    if pending < PARTICLES_PER_JOB {
        for emitter in &mut *emitters {
            emitter.update(delta, jobs);
        }
    } else {
        jobs.scope(|s| {
            for emitter in &mut *emitters {
                s.spawn(move || emitter.update(delta, jobs));
            }
        });
    }
    particles.clear();
    for emitter in &mut *emitters {
        if !emitter.is_empty() {
            particles.push_group(emitter.group(), emitter.len());
        }
    }
    let alone = particles.len() < PARTICLES_PER_JOB;
    let mut groups = particles.groups_mut();
    jobs.scope(|s| {
        for emitter in &mut *emitters {
            if emitter.is_empty() {
                continue;
            }
            let (_, out) = groups
                .next()
                .expect("one group was pushed for each emitter with particles");
            if alone {
                emitter.write(out, projection, jobs);
            } else {
                s.spawn(move || emitter.write(out, projection, jobs));
            }
        }
    });
}
