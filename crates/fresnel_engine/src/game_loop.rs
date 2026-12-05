//! The game loop, without the window and the renderer: the ticks and the frame each frame runs.

use std::time::Duration;

use fresnel_ecs::{Schedule, World};
use fresnel_input::Input;
use fresnel_jobs::JobSystem;
use fresnel_platform::Event;
use fresnel_spatial::keep_previous_positions;

use crate::step::FixedStep;
use crate::{Actions, Exit, Time};

/// Whether the game loop goes on after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    /// The next frame runs.
    Continue,
    /// The window was closed, or a system asked to exit.
    Exit,
}

/// The world of a game and its two schedules, run frame by frame.
pub(crate) struct GameLoop {
    world: World,
    tick: Schedule,
    frame: Schedule,
    step: FixedStep,
}

impl GameLoop {
    /// The loop of `world`, which gets the resources of the engine: the [`Actions`] of `input`,
    /// the [`Time`] and the [`Exit`].
    pub(crate) fn new(mut world: World, input: Input, tick: Schedule, frame: Schedule) -> Self {
        world.insert_resource(Actions::new(input));
        world.insert_resource(Time::default());
        world.insert_resource(Exit::default());
        Self {
            world,
            tick,
            frame,
            step: FixedStep::default(),
        }
    }

    /// The world of the game.
    pub(crate) fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Runs one frame, `elapsed` after the previous one, with the `events` of the platform
    /// received since: the ticks the elapsed time requires, then the frame schedule once.
    ///
    /// # Panics
    ///
    /// Panics if a system removed a resource of the engine, or resumes the panic of a system.
    pub(crate) fn run_frame(
        &mut self,
        events: &[Event],
        elapsed: Duration,
        jobs: &JobSystem,
    ) -> Flow {
        if events
            .iter()
            .any(|event| matches!(event, Event::Quit | Event::CloseRequested { .. }))
        {
            return Flow::Exit;
        }
        self.actions().update(events);

        for _ in 0..self.step.advance(elapsed) {
            keep_previous_positions(&mut self.world);
            self.actions().sample_tick();
            self.tick.run(&mut self.world, jobs);
            if self.exit_requested() {
                return Flow::Exit;
            }
        }

        *self
            .world
            .resource_mut::<Time>()
            .expect("the systems of the game do not remove the `Time` of the engine") =
            Time::new(elapsed, self.step.alpha());
        self.frame.run(&mut self.world, jobs);
        if self.exit_requested() {
            Flow::Exit
        } else {
            Flow::Continue
        }
    }

    /// The actions of the game.
    fn actions(&mut self) -> &mut Actions {
        self.world
            .resource_mut::<Actions>()
            .expect("the systems of the game do not remove the `Actions` of the engine")
    }

    /// Whether a system asked to exit.
    fn exit_requested(&self) -> bool {
        self.world
            .resource::<Exit>()
            .expect("the systems of the game do not remove the `Exit` of the engine")
            .is_requested()
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{AssetConfig, Assets, Image};
    use fresnel_ecs::{Res, ResMut, Resource, TICK_DURATION};
    use fresnel_input::ButtonAction;
    use fresnel_jobs::JobConfig;
    use fresnel_math::WorldPos;
    use fresnel_platform::Key;
    use fresnel_render::{Placement, Sprite};
    use std::sync::Arc;

    use fresnel_math::Vec2;
    use fresnel_spatial::{SpatialConfig, SpatialIndex};

    use super::*;
    use crate::Position;
    use crate::app::engine_schedules;
    use crate::interpolation::interpolate_sprites;

    /// What the systems of the tests saw.
    #[derive(Default)]
    struct Seen {
        ticks: u32,
        frames: u32,
        /// The ticks that saw the jump just pressed.
        tick_jumps: u32,
        /// The frames that saw the jump just pressed.
        frame_jumps: u32,
    }
    impl Resource for Seen {}

    struct Jump(ButtonAction);
    impl Resource for Jump {}

    fn count_tick(mut seen: ResMut<Seen>, actions: Res<Actions>, jump: Res<Jump>) {
        seen.ticks += 1;
        seen.tick_jumps += u32::from(actions.tick().just_pressed(jump.0));
    }

    fn count_frame(mut seen: ResMut<Seen>, actions: Res<Actions>, jump: Res<Jump>) {
        seen.frames += 1;
        seen.frame_jumps += u32::from(actions.frame().just_pressed(jump.0));
    }

    fn move_east(mut positions: fresnel_ecs::Query<&mut Position>) {
        for position in &mut positions {
            position.current += fresnel_math::Vec3::X;
        }
    }

    fn exit_at_once(mut exit: ResMut<Exit>) {
        exit.request();
    }

    fn jobs() -> JobSystem {
        JobSystem::new(JobConfig { worker_count: 1 }).unwrap()
    }

    /// A loop that counts its ticks and its frames, with a `jump` bound to `Space`.
    fn counting_loop() -> GameLoop {
        let mut input = Input::new();
        let jump = input.add_button("jump");
        input.bind(jump, Key::Space);
        let mut world = World::new();
        world.insert_resource(Seen::default());
        world.insert_resource(Jump(jump));
        let mut tick = Schedule::new();
        tick.add_system(count_tick);
        let mut frame = Schedule::new();
        frame.add_system(count_frame);
        GameLoop::new(world, input, tick, frame)
    }

    fn seen(game: &mut GameLoop) -> &Seen {
        game.world_mut().resource::<Seen>().unwrap()
    }

    fn press_space() -> Event {
        Event::KeyPressed {
            key: Key::Space,
            repeat: false,
        }
    }

    #[test]
    fn each_frame_runs_the_ticks_of_its_time_then_the_frame_schedule() {
        let jobs = jobs();
        let mut game = counting_loop();
        assert_eq!(
            game.run_frame(&[], TICK_DURATION * 3, &jobs),
            Flow::Continue
        );
        assert_eq!((seen(&mut game).ticks, seen(&mut game).frames), (3, 1));
        game.run_frame(&[], TICK_DURATION / 2, &jobs);
        assert_eq!((seen(&mut game).ticks, seen(&mut game).frames), (3, 2));
        game.run_frame(&[], TICK_DURATION / 2, &jobs);
        assert_eq!((seen(&mut game).ticks, seen(&mut game).frames), (4, 3));
    }

    #[test]
    fn the_time_of_the_frame_gives_its_alpha() {
        let jobs = jobs();
        let mut game = counting_loop();
        game.run_frame(&[], TICK_DURATION * 5 / 4, &jobs);
        let time = *game.world_mut().resource::<Time>().unwrap();
        assert_eq!(time.delta(), TICK_DURATION * 5 / 4);
        assert!((time.alpha() - 0.25).abs() < 1e-4);
    }

    #[test]
    fn a_press_waits_for_the_next_tick_and_only_the_first_sees_it() {
        let jobs = jobs();
        let mut game = counting_loop();
        // No tick runs in this frame: the frame sees the press at once.
        game.run_frame(&[press_space()], TICK_DURATION / 2, &jobs);
        assert_eq!(seen(&mut game).frame_jumps, 1);
        assert_eq!(seen(&mut game).tick_jumps, 0);
        // Two ticks run in this one: the first sees the press, the second does not.
        game.run_frame(&[], TICK_DURATION * 2, &jobs);
        assert_eq!(seen(&mut game).ticks, 2);
        assert_eq!(seen(&mut game).tick_jumps, 1);
        assert_eq!(seen(&mut game).frame_jumps, 1);
    }

    #[test]
    fn closing_the_window_stops_the_loop_before_any_system() {
        let jobs = jobs();
        let mut game = counting_loop();
        let flow = game.run_frame(&[Event::Quit], TICK_DURATION, &jobs);
        assert_eq!(flow, Flow::Exit);
        assert_eq!((seen(&mut game).ticks, seen(&mut game).frames), (0, 0));
    }

    #[test]
    fn a_system_that_requests_exit_stops_the_loop() {
        let jobs = jobs();
        let mut tick = Schedule::new();
        tick.add_system(exit_at_once);
        let mut game = GameLoop::new(World::new(), Input::new(), tick, Schedule::new());
        assert_eq!(
            game.run_frame(&[], TICK_DURATION / 2, &jobs),
            Flow::Continue
        );
        assert_eq!(game.run_frame(&[], TICK_DURATION, &jobs), Flow::Exit);
    }

    #[test]
    fn a_frame_system_that_requests_exit_stops_the_loop() {
        let jobs = jobs();
        let mut frame = Schedule::new();
        frame.add_system(exit_at_once);
        let mut game = GameLoop::new(World::new(), Input::new(), Schedule::new(), frame);
        assert_eq!(game.run_frame(&[], TICK_DURATION / 2, &jobs), Flow::Exit);
    }

    #[test]
    fn sprites_are_drawn_between_the_last_two_ticks() {
        let jobs = jobs();
        let mut assets = Assets::new(
            Arc::new(JobSystem::new(JobConfig { worker_count: 0 }).unwrap()),
            AssetConfig::new(std::env::temp_dir()),
        )
        .unwrap();
        let image = assets.load::<Image>("fresnel_engine_test_unused.png");

        let mut world = World::new();
        let walker = world.spawn((
            Position::new(WorldPos::ZERO),
            Sprite::new(image, Placement::grid(0, 0, 0)),
        ));
        let tile = world.spawn(Sprite::new(image, Placement::grid(4, 4, 0)));
        let mut tick = Schedule::new();
        tick.add_system(move_east);
        let mut frame = Schedule::new();
        frame.add_system(interpolate_sprites);
        let mut game = GameLoop::new(world, Input::new(), tick, frame);

        // Two ticks move the walker from 0 to 2: the frame, a quarter of a tick after the
        // last one, draws it a quarter of the way from 1 to 2.
        game.run_frame(&[], TICK_DURATION * 9 / 4, &jobs);
        let world = game.world_mut();
        let placement = world.get::<Sprite>(walker).unwrap().placement;
        let Placement::Free(drawn) = placement else {
            panic!("the walker is placed freely, not {placement:?}");
        };
        assert!((drawn.0 - WorldPos::new(1.25, 0.0, 0.0).0).length() < 1e-3);
        // A sprite without a position keeps its placement.
        assert_eq!(
            world.get::<Sprite>(tile).unwrap().placement,
            Placement::grid(4, 4, 0)
        );
    }

    #[test]
    fn the_spatial_index_finds_the_entities_where_the_ticks_left_them() {
        let jobs = jobs();
        let mut world = World::new();
        world.insert_resource(SpatialIndex::new(SpatialConfig::default()));
        let walker = world.spawn(Position::new(WorldPos::ZERO));
        let (mut tick, frame) = engine_schedules();
        tick.add_system(move_east);
        let mut game = GameLoop::new(world, Input::new(), tick, frame);

        // Three ticks move the walker from 0 to 3: the frame finds it there.
        game.run_frame(&[], TICK_DURATION * 3, &jobs);
        let index = game.world_mut().resource::<SpatialIndex>().unwrap();
        assert_eq!(
            index.near(Vec2::new(3.0, 0.0), 0.1).collect::<Vec<_>>(),
            [walker]
        );
        assert_eq!(index.near(Vec2::ZERO, 0.1).count(), 0);
    }
}
