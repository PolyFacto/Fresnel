//! The game loop, without the window and the renderer: the ticks and the frame each frame runs.

use std::time::Duration;

use fresnel_debug::DebugDraw;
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
    /// the [`Time`] and the [`Exit`], and a hidden [`DebugDraw`], its action declared in
    /// `input`, unless the world holds one already, as the setup of an app leaves it.
    pub(crate) fn new(mut world: World, mut input: Input, tick: Schedule, frame: Schedule) -> Self {
        if world.resource::<DebugDraw>().is_none() {
            let debug = DebugDraw::new(&mut input);
            world.insert_resource(debug);
        }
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
        // Before the ticks, so that the lines they draw are drawn with those of the frame.
        let toggle_pressed = self.debug().toggle_pressed(
            self.world
                .resource::<Actions>()
                .expect("the systems of the game do not remove the `Actions` of the engine")
                .frame(),
        );
        let debug = self.debug_mut();
        debug.begin_frame();
        if toggle_pressed {
            debug.toggle();
        }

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

    /// The debug drawing of the game.
    fn debug(&self) -> &DebugDraw {
        self.world
            .resource::<DebugDraw>()
            .expect("the systems of the game do not remove the `DebugDraw` of the engine")
    }

    /// The debug drawing of the game, to change.
    fn debug_mut(&mut self) -> &mut DebugDraw {
        self.world
            .resource_mut::<DebugDraw>()
            .expect("the systems of the game do not remove the `DebugDraw` of the engine")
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
    use fresnel_ecs::{Query, Res, ResMut, Resource, TICK_DURATION, TICK_RATE_HZ};
    use fresnel_input::ButtonAction;
    use fresnel_jobs::JobConfig;
    use fresnel_math::WorldPos;
    use fresnel_platform::Key;
    use fresnel_render::{Light, Placement, Sprite};
    use std::sync::Arc;

    use fresnel_math::Vec2;
    use fresnel_physics::{Collider, Physics, PhysicsConfig, Sensor, Shape, Velocity};
    use fresnel_spatial::{SpatialConfig, SpatialIndex};

    use super::*;
    use crate::Position;
    use crate::app::{add_engine_frame_end, add_engine_tick_end, engine_schedules};
    use crate::interpolation::{interpolate_lights, interpolate_sprites};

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
    fn sprites_and_lights_are_drawn_between_the_last_two_ticks() {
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
        let torch = world.spawn((Position::new(WorldPos::ZERO), Light::default()));
        let lamp = world.spawn(Light::default().with_position(WorldPos::new(4.0, 4.0, 0.0)));
        let mut tick = Schedule::new();
        tick.add_system(move_east);
        let mut frame = Schedule::new();
        frame
            .add_system(interpolate_sprites)
            .add_system(interpolate_lights);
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
        let lit_from = world.get::<Light>(torch).unwrap().position;
        assert!((lit_from.0 - WorldPos::new(1.25, 0.0, 0.0).0).length() < 1e-3);
        // A sprite or a light without a position keeps its own.
        assert_eq!(
            world.get::<Sprite>(tile).unwrap().placement,
            Placement::grid(4, 4, 0)
        );
        assert_eq!(
            world.get::<Light>(lamp).unwrap().position,
            WorldPos::new(4.0, 4.0, 0.0)
        );
    }

    /// The animation a frame system of the test switches the animators to, once it is set.
    struct SwitchTo(Option<fresnel_assets::Handle<fresnel_anim::Animation>>);
    impl Resource for SwitchTo {}

    fn switch_animation(
        mut animators: fresnel_ecs::Query<&mut fresnel_anim::Animator>,
        switch: Res<SwitchTo>,
    ) {
        if let Some(animation) = switch.0 {
            for animator in &mut animators {
                animator.play(animation);
            }
        }
    }

    /// Writes a transparent PNG image of `width` by `height` pixels to `path`.
    fn write_png(path: &std::path::Path, width: u32, height: u32) {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels = vec![0; (width * height * 4) as usize];
            writer.write_image_data(&pixels).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn the_frame_schedule_animates_the_sprites_after_the_systems_of_the_game() {
        use fresnel_anim::{Animation, AnimationLoader, Animator};
        use fresnel_assets::LoadState;
        use fresnel_render::Region;

        let jobs = jobs();
        let folder = tempfile::tempdir().unwrap();
        write_png(&folder.path().join("sheet.png"), 16, 8);
        for (name, row, mode) in [("walk.anim", 0, "Loop"), ("jump.anim", 1, "Once")] {
            // Both animations read the same sheet: `walk` has 1 direction, its first row, and
            // `jump` 2 directions, its two rows.
            let text = format!(
                "(sheet: \"sheet.png\", frame_size: (4, 4), directions: {directions}, \
                 frames: 4, frame_duration_ms: 100, mode: {mode})",
                directions = row + 1
            );
            std::fs::write(folder.path().join(name), text).unwrap();
        }
        let mut assets = Assets::new(
            Arc::new(JobSystem::new(JobConfig::default()).unwrap()),
            AssetConfig::new(folder.path()),
        )
        .unwrap();
        assets.register_loader(AnimationLoader);
        let walk = assets.load::<Animation>("walk.anim");
        let jump = assets.load::<Animation>("jump.anim");
        let sheet = assets.load::<Image>("sheet.png");
        let start = std::time::Instant::now();
        while [walk, jump]
            .iter()
            .any(|&animation| assets.state(animation) == LoadState::Loading)
            || assets.state(sheet) == LoadState::Loading
        {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(10));
            assets.update();
        }
        let standing = assets.load::<Image>("standing.png");

        let mut world = World::new();
        world.insert_resource(assets);
        world.insert_resource(SwitchTo(None));
        // Facing -x: the row 0 of `walk`, the row 1 of `jump`.
        let hero = world.spawn((
            Animator::new(walk).with_facing(Vec2::NEG_X),
            Sprite::new(standing, WorldPos::ZERO),
        ));
        let mut frame = Schedule::new();
        frame.add_system(switch_animation);
        add_engine_frame_end(&mut frame);
        let mut game = GameLoop::new(world, Input::new(), Schedule::new(), frame);

        let delta = std::time::Duration::from_millis(150);
        game.run_frame(&[], delta, &jobs);
        let sprite = *game.world_mut().get::<Sprite>(hero).unwrap();
        assert_eq!(sprite.image, sheet);
        assert_eq!(sprite.region, Some(Region::new(4, 0, 4, 4)));

        // A switch made by a system of the game shows in the same frame: the new animation
        // starts, then advances by the time of the frame, to its frame 1.
        game.world_mut().resource_mut::<SwitchTo>().unwrap().0 = Some(jump);
        game.run_frame(&[], delta, &jobs);
        let sprite = *game.world_mut().get::<Sprite>(hero).unwrap();
        assert_eq!(sprite.region, Some(Region::new(4, 4, 4, 4)));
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

    /// Sets the velocity of the walkers, as a game does from the actions of the player.
    fn walk_east(mut walkers: Query<&mut Velocity>) {
        for velocity in &mut walkers {
            velocity.0 = Vec2::new(TILES_PER_SECOND_EAST, 0.0);
        }
    }

    /// The speed `walk_east` gives, in tiles per second: one tile per tick.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the rate of the ticks fits in an f32"
    )]
    const TILES_PER_SECOND_EAST: f32 = TICK_RATE_HZ as f32;

    #[test]
    fn the_physics_moves_the_bodies_after_the_systems_of_the_game() {
        let jobs = jobs();
        let mut world = World::new();
        world.insert_resource(SpatialIndex::new(SpatialConfig::default()));
        world.insert_resource(Physics::new(
            SpatialConfig::default(),
            PhysicsConfig::default(),
        ));
        let walker = world.spawn((
            Position::new(WorldPos::ZERO),
            Collider::new(Shape::circle(0.5)),
            Velocity::default(),
        ));
        world.spawn((
            Position::new(WorldPos::new(4.0, 0.0, 0.0)),
            Collider::new(Shape::rect(Vec2::ONE)),
        ));
        let door = world.spawn((
            Position::new(WorldPos::new(1.5, 0.0, 0.0)),
            Sensor::new(Shape::circle(0.5)),
        ));
        let (mut tick, frame) = engine_schedules();
        tick.add_system(walk_east);
        add_engine_tick_end(&mut tick);
        let mut game = GameLoop::new(world, Input::new(), tick, frame);

        // The velocity set by the game moves the walker in the same tick: one tile.
        game.run_frame(&[], TICK_DURATION, &jobs);
        let world = game.world_mut();
        let x = world.get::<Position>(walker).unwrap().current.0.x;
        assert!((x - 1.0).abs() < 1.0e-5, "{x}");
        assert_eq!(world.get::<Sensor>(door).unwrap().entered(), [walker]);

        // Then the wall stops it, half a tile before its side.
        game.run_frame(&[], TICK_DURATION * 3, &jobs);
        let x = game
            .world_mut()
            .get::<Position>(walker)
            .unwrap()
            .current
            .0
            .x;
        assert!(x <= 3.0 && x > 2.99, "{x}");
    }

    /// Draws a line in each tick, as a tick system of a game may.
    #[cfg(debug_assertions)]
    fn draw_in_tick(mut debug: ResMut<fresnel_debug::DebugDraw>) {
        debug.line(
            WorldPos::ZERO,
            WorldPos::new(1.0, 0.0, 0.0),
            [255, 0, 0, 255],
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_toggle_action_shows_the_debug_drawing_of_the_shapes_of_the_physics() {
        use fresnel_debug::{
            BODY_COLOR, CIRCLE_SEGMENTS, DEFAULT_TOGGLE_KEY, DebugDraw, SENSOR_COLOR,
        };

        let jobs = jobs();
        let folder = tempfile::tempdir().unwrap();
        let assets = Assets::new(
            Arc::new(JobSystem::new(JobConfig::default()).unwrap()),
            AssetConfig::new(folder.path()),
        )
        .unwrap();
        let mut world = World::new();
        world.insert_resource(assets);
        world.spawn((
            Position::new(WorldPos::ZERO),
            Collider::new(Shape::rect(Vec2::ONE)).with_height(1.0),
        ));
        world.spawn((
            Position::new(WorldPos::new(0.0, 5.0, 0.0)),
            Sensor::new(Shape::circle(1.0)),
        ));
        let mut tick = Schedule::new();
        tick.add_system(move_east).add_system(draw_in_tick);
        let mut frame = Schedule::new();
        add_engine_frame_end(&mut frame);
        let mut game = GameLoop::new(world, Input::new(), tick, frame);
        let lines = |game: &mut GameLoop| {
            game.world_mut()
                .resource::<DebugDraw>()
                .unwrap()
                .lines()
                .to_vec()
        };

        // Hidden when the game starts.
        game.run_frame(&[], TICK_DURATION, &jobs);
        assert_eq!(lines(&mut game), []);

        // Two ticks move the entities from 1 to 3: the frame, a quarter of a tick after the last
        // one, draws them a quarter of the way from 2 to 3, as their sprites. The lines of both
        // ticks are drawn too.
        let press = Event::KeyPressed {
            key: DEFAULT_TOGGLE_KEY,
            repeat: false,
        };
        game.run_frame(&[press], TICK_DURATION * 9 / 4, &jobs);
        let drawn = lines(&mut game);
        let circle = usize::from(CIRCLE_SEGMENTS);
        let bodies: Vec<_> = drawn
            .iter()
            .filter(|line| line.color == BODY_COLOR)
            .collect();
        assert_eq!(bodies.len(), 12);
        assert!((bodies[0].from.0 - WorldPos::new(1.75, -0.5, 0.0).0).length() < 1e-3);
        let sensors = drawn
            .iter()
            .filter(|line| line.color == SENSOR_COLOR)
            .count();
        assert_eq!(sensors, circle);
        assert_eq!(drawn.len(), 12 + circle + 2);

        // Each frame forgets the lines of the previous one: without a tick, only the shapes.
        game.run_frame(&[], TICK_DURATION / 4, &jobs);
        assert_eq!(lines(&mut game).len(), 12 + circle);

        // Pressed again, the action hides it.
        let release = Event::KeyReleased {
            key: DEFAULT_TOGGLE_KEY,
        };
        game.run_frame(&[release], TICK_DURATION / 4, &jobs);
        game.run_frame(&[press], TICK_DURATION / 4, &jobs);
        assert_eq!(lines(&mut game), []);
    }
}
