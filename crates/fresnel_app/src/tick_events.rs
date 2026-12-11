//! Events of the simulation: read in their tick by the simulation, and over the frame's ticks by the presentation.

use fresnel_ecs::{Resource, World};

use crate::phase::Phase;

/// What happened in the simulation, events of type `E`, a resource ([`App::add_tick_events`](crate::App::add_tick_events)
/// adds it): simulation systems [`send`](Self::send) them, read those of the running tick with
/// [`current`](Self::current), and the presentation reads those of every tick of its frame with
/// [`of_frame`](Self::of_frame).
///
/// A frame runs 0, 1 or several ticks before its presentation (at 30 frames per second, two ticks at 60 Hz): what
/// happened in each of them reaches the presentation once, so that no impact goes unheard and none is heard
/// twice. A run without presentation ([`App::run_ticks`](crate::App::run_ticks), a server) keeps only the running
/// tick's events.
///
/// ```
/// use std::time::Duration;
///
/// use fresnel_app::{App, AppSettings, TickEvents};
/// use fresnel_ecs::{Res, ResMut};
/// use fresnel_jobs::JobSystem;
///
/// struct Hit { strength: f32 }
///
/// let jobs = JobSystem::new()?;
/// let mut app = App::new(AppSettings::new(0));
/// app.add_tick_events::<Hit>();
/// let (schedule, world) = app.simulation_mut();
/// let stage = schedule.add_stage("game.hits");
/// schedule.add_system(world, stage, "game.hit", |mut hits: ResMut<TickEvents<Hit>>| {
///     hits.send(Hit { strength: 1.0 });
/// });
/// let (schedule, world) = app.presentation_mut();
/// let stage = schedule.add_stage("game.sounds");
/// schedule.add_system(world, stage, "game.hit_sounds", |hits: Res<TickEvents<Hit>>| {
///     for hit in hits.of_frame() { /* play a sound as loud as `hit.strength` */ }
/// });
/// // 50 ms: three ticks at 60 Hz, then the presentation, which reads three hits.
/// app.frame(Duration::from_millis(50), &jobs)?;
/// assert_eq!(app.world().resource::<TickEvents<Hit>>().expect("added").of_frame().len(), 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct TickEvents<E> {
    /// The events no presentation has read yet, oldest first, the running tick's last.
    events: Vec<E>,
    /// Where the running tick's events start in `events`.
    tick_start: usize,
    /// The running tick, once one has begun.
    tick: Option<u64>,
    /// Whether the tick about to begin belongs to a frame, whose presentation reads its events.
    is_in_frame: bool,
    /// Whether a presentation began since the kept events were sent: it read them.
    is_presented: bool,
}

impl<E: Send + Sync + 'static> Resource for TickEvents<E> {}

impl<E> Default for TickEvents<E> {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            tick_start: 0,
            tick: None,
            is_in_frame: false,
            is_presented: false,
        }
    }
}

impl<E> TickEvents<E> {
    /// Reports `event`, in the running tick: simulation systems only.
    pub fn send(&mut self, event: E) {
        self.events.push(event);
    }

    /// The events of the running tick, in the order sent: what the simulation reads.
    pub fn current(&self) -> impl ExactSizeIterator<Item = &E> {
        self.events[self.tick_start..].iter()
    }

    /// The events of the running tick, to reorder them before other systems read them.
    pub fn current_mut(&mut self) -> &mut [E] {
        &mut self.events[self.tick_start..]
    }

    /// The events of every tick the frame ran, in the order sent: what the presentation reads. Empty in a frame
    /// that ran no tick.
    pub fn of_frame(&self) -> impl ExactSizeIterator<Item = &E> {
        self.events.iter()
    }

    /// Makes `tick` the running tick. The events of the ticks before are dropped, unless they belong to a frame
    /// whose presentation has not run yet; a tick that runs again, after it failed, drops what it sent the first
    /// time.
    fn begin_tick(&mut self, tick: u64) {
        if self.tick == Some(tick) {
            self.events.truncate(self.tick_start);
            return;
        }
        if !self.is_in_frame || self.is_presented {
            self.events.clear();
            self.is_presented = false;
        }
        self.tick_start = self.events.len();
        self.tick = Some(tick);
        self.is_in_frame = false;
    }

    /// Prepares for `phase`: the input schedule comes before a tick of a frame; the presentation reads the
    /// events of the frame's ticks, which a frame without tick no longer has.
    fn begin_phase(&mut self, phase: Phase) {
        match phase {
            Phase::Input => self.is_in_frame = true,
            Phase::Presentation => {
                if self.is_presented {
                    self.events.clear();
                    self.tick_start = 0;
                }
                self.is_presented = true;
            }
        }
    }
}

/// Makes `tick` the running tick of the events of type `E` in `world`: called by the simulation before each tick.
pub(crate) fn begin_tick<E: Send + Sync + 'static>(world: &mut World, tick: u64) {
    if let Some(events) = world.resource_mut::<TickEvents<E>>() {
        events.begin_tick(tick);
    }
}

/// Prepares the events of type `E` in `world` for `phase`: a phase hook.
pub(crate) fn begin_phase<E: Send + Sync + 'static>(world: &mut World, phase: Phase) {
    if let Some(events) = world.resource_mut::<TickEvents<E>>() {
        events.begin_phase(phase);
    }
}

#[cfg(test)]
mod tests {
    use std::num::{NonZeroU32, NonZeroUsize};
    use std::time::Duration;

    use fresnel_ecs::{Res, ResMut, Resource};
    use fresnel_jobs::JobSystem;

    use crate::{App, AppSettings, SimulationTime, TickEvents};

    /// Ticks per second of the tests' apps: a tick lasts 20 ms.
    const TICK_RATE_HZ: u32 = 50;
    /// Duration of a tick at [`TICK_RATE_HZ`].
    const TICK: Duration = Duration::from_millis(20);

    /// What the presentation read, frame by frame, and the simulation, tick by tick.
    #[derive(Default)]
    struct Read {
        frames: Vec<Vec<u64>>,
        ticks: Vec<Vec<u64>>,
    }
    impl Resource for Read {}

    fn jobs() -> JobSystem {
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker thread")
    }

    /// An app whose simulation sends its tick's number as an event, and reads its tick's events, and whose
    /// presentation reads the frame's.
    fn app() -> App {
        let mut app = App::new(AppSettings {
            tick_rate_hz: NonZeroU32::new(TICK_RATE_HZ).expect("not zero"),
            ..AppSettings::new(0)
        });
        app.add_tick_events::<u64>();
        app.world_mut().insert_resource(Read::default());
        let (schedule, world) = app.simulation_mut();
        let stage = schedule.add_stage("test.send");
        schedule.add_system(
            world,
            stage,
            "test.send",
            |time: Res<SimulationTime>, mut events: ResMut<TickEvents<u64>>| {
                events.send(time.tick());
            },
        );
        let stage = schedule.add_stage("test.read_tick");
        schedule.add_system(
            world,
            stage,
            "test.read_tick",
            |events: Res<TickEvents<u64>>, mut read: ResMut<Read>| {
                read.ticks.push(events.current().copied().collect());
            },
        );
        let (schedule, world) = app.presentation_mut();
        let stage = schedule.add_stage("test.read_frame");
        schedule.add_system(
            world,
            stage,
            "test.read_frame",
            |events: Res<TickEvents<u64>>, mut read: ResMut<Read>| {
                read.frames.push(events.of_frame().copied().collect());
            },
        );
        app
    }

    fn read(app: &App) -> &Read {
        app.world().resource::<Read>().expect("added by `app`")
    }

    #[test]
    fn the_presentation_reads_every_tick_of_its_frame_once() {
        let jobs = jobs();
        let mut app = app();
        app.frame(TICK * 3, &jobs).expect("the frame runs");
        app.frame(TICK / 2, &jobs).expect("the frame runs");
        app.frame(TICK, &jobs).expect("the frame runs");
        assert_eq!(read(&app).frames, [vec![0, 1, 2], vec![], vec![3]]);
    }

    #[test]
    fn the_simulation_reads_its_own_tick_only() {
        let jobs = jobs();
        let mut app = app();
        app.frame(TICK * 2, &jobs).expect("the frame runs");
        app.run_ticks(1, &jobs).expect("the tick runs");
        assert_eq!(read(&app).ticks, [vec![0], vec![1], vec![2]]);
    }

    #[test]
    fn without_presentation_only_the_running_tick_is_kept() {
        let jobs = jobs();
        let mut app = app();
        app.run_ticks(100, &jobs).expect("the ticks run");
        let events = app
            .world()
            .resource::<TickEvents<u64>>()
            .expect("added by `app`");
        assert_eq!(events.of_frame().copied().collect::<Vec<_>>(), [99]);
    }

    #[test]
    fn a_tick_run_again_drops_what_it_sent_the_first_time() {
        let mut events = TickEvents::<u64>::default();
        events.begin_tick(0);
        events.send(7);
        events.begin_tick(0);
        events.send(8);
        assert_eq!(events.current().copied().collect::<Vec<_>>(), [8]);
    }
}
