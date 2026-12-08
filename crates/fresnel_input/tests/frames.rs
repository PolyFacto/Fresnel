//! Actions turned into commands by the input schedule, through frames of every length: each tick sees the held
//! buttons, each press reaches one tick and one frame, whatever the frame rate.

use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use fresnel_app::{App, AppSettings, InputCommands, SimulationTime};
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_jobs::JobSystem;

/// Tick rate of the tests: a tick lasts 20 ms, a whole number of nanoseconds.
const TICK_RATE_HZ: u32 = 50;
/// Duration of a tick at [`TICK_RATE_HZ`].
const TICK: Duration = Duration::from_millis(20);

const JUMP: ButtonAction = ButtonAction::new("test.jump");
const SPACE: ButtonInput = ButtonInput::Key(KeyCode::Space);

/// What the input schedule sends, from the jump action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    /// The action was pressed since the previous tick.
    Jump,
    /// The action is held.
    Hold,
    /// The action was released since the previous tick.
    Land,
}

/// What the simulation received, tick by tick, and what the presentation saw, frame by frame.
#[derive(Default)]
struct Seen {
    commands: Vec<(u64, Command)>,
    frame_presses: Vec<bool>,
}
impl Resource for Seen {}

fn send_commands(actions: Res<Actions>, mut commands: ResMut<InputCommands<Command>>) {
    if actions.just_pressed(JUMP) {
        commands.send(Command::Jump);
    }
    if actions.is_pressed(JUMP) {
        commands.send(Command::Hold);
    }
    if actions.just_released(JUMP) {
        commands.send(Command::Land);
    }
}

fn receive_commands(
    time: Res<SimulationTime>,
    commands: Res<InputCommands<Command>>,
    mut seen: ResMut<Seen>,
) {
    let tick = time.tick();
    seen.commands
        .extend(commands.current().map(|&command| (tick, command)));
}

fn see_frame_presses(actions: Res<Actions>, mut seen: ResMut<Seen>) {
    seen.frame_presses.push(actions.just_pressed(JUMP));
}

/// An app whose input schedule turns the jump action into commands, whose simulation records them, and whose
/// presentation records whether each frame saw a press.
fn app() -> App {
    let mut app = App::new(AppSettings {
        tick_rate_hz: NonZeroU32::new(TICK_RATE_HZ).expect("not zero"),
        ..AppSettings::new(0)
    });
    app.add_input_stream::<Command>();
    app.world_mut().insert_resource(Seen::default());
    let mut bindings = Bindings::new();
    bindings.bind_button(JUMP, SPACE);
    fresnel_input::add_actions(&mut app, bindings);
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("test.input");
    schedule.add_system(world, stage, "test.send_commands", send_commands);
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("test.simulation");
    schedule.add_system(world, stage, "test.receive_commands", receive_commands);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("test.presentation");
    schedule.add_system(world, stage, "test.see_frame_presses", see_frame_presses);
    app
}

fn jobs() -> JobSystem {
    JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker thread")
}

fn actions(app: &mut App) -> &mut Actions {
    app.world_mut()
        .resource_mut::<Actions>()
        .expect("the app has actions")
}

fn seen(app: &App) -> &Seen {
    app.world()
        .resource::<Seen>()
        .expect("the app holds `Seen`")
}

fn frame(app: &mut App, jobs: &JobSystem, elapsed: Duration) {
    app.frame(elapsed, jobs)
        .expect("the app holds every resource");
}

#[test]
fn a_tap_in_frames_without_a_tick_reaches_the_next_tick_once() {
    let (mut app, jobs) = (app(), jobs());
    // A 200 Hz display: frames of a quarter of a tick, the first three run no tick.
    let short_frame = TICK / 4;
    actions(&mut app).press(SPACE);
    frame(&mut app, &jobs, short_frame);
    actions(&mut app).release(SPACE);
    for _ in 0..3 {
        frame(&mut app, &jobs, short_frame);
    }
    frame(&mut app, &jobs, TICK);
    assert_eq!(app.next_tick(), 2);
    assert_eq!(
        seen(&app).commands,
        [(0, Command::Jump), (0, Command::Land)]
    );
    assert_eq!(seen(&app).frame_presses, [true, false, false, false, false]);
}

#[test]
fn a_frame_of_two_ticks_sees_a_held_button_twice_and_its_press_once() {
    let (mut app, jobs) = (app(), jobs());
    // A 25 Hz display: two ticks per frame.
    actions(&mut app).press(SPACE);
    frame(&mut app, &jobs, TICK * 2);
    frame(&mut app, &jobs, TICK * 2);
    use Command::{Hold, Jump};
    assert_eq!(
        seen(&app).commands,
        [(0, Jump), (0, Hold), (1, Hold), (2, Hold), (3, Hold)]
    );
    assert_eq!(seen(&app).frame_presses, [true, false]);
}

#[test]
fn a_release_reaches_the_next_tick_once() {
    let (mut app, jobs) = (app(), jobs());
    actions(&mut app).press(SPACE);
    frame(&mut app, &jobs, TICK);
    actions(&mut app).release(SPACE);
    // Half a tick: no tick runs, the release waits.
    frame(&mut app, &jobs, TICK / 2);
    frame(&mut app, &jobs, TICK);
    frame(&mut app, &jobs, TICK);
    use Command::{Hold, Jump, Land};
    assert_eq!(seen(&app).commands, [(0, Jump), (0, Hold), (1, Land)]);
}
