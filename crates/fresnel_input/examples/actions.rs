//! Opens a window and prints the actions of a small game as they change, read once per frame and
//! sampled once per fixed tick.
//!
//! Checks the actions by hand with real devices: run it with
//! `cargo run -p fresnel_input --example actions`, then move with `WASD`, the arrows or the left
//! stick, jump with `Space` or the south button, attack with the left mouse button or the right
//! trigger. `Tab` swaps the jump between `Space` and `Enter`, to check rebinding while running.
//! `Escape` or the close button quits.

use std::time::{Duration, Instant};

use fresnel_input::{Axis2dBinding, AxisDirection, ButtonBinding, Input, Stick};
use fresnel_platform::{
    Event, GamepadAxis, GamepadButton, Key, MouseButton, Platform, WindowConfig,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
/// The pause between two frames: about 60 frames per second.
const FRAME: Duration = Duration::from_millis(16);
/// The length of a fixed tick: 60 ticks per second, as in the engine.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut platform = Platform::new()?;
    let _window = platform.create_window(&WindowConfig::new("fresnel_input", WIDTH, HEIGHT))?;

    let mut input = Input::new();
    let movement = input.add_axis_2d("move");
    input.bind(movement, Axis2dBinding::WASD);
    input.bind(movement, Axis2dBinding::ARROWS);
    input.bind(movement, Stick::Left);
    let jump = input.add_button("jump");
    input.bind(jump, Key::Space);
    input.bind(jump, GamepadButton::South);
    let attack = input.add_button("attack");
    input.bind(attack, MouseButton::Left);
    input.bind(
        attack,
        ButtonBinding::GamepadAxis(GamepadAxis::RightTrigger, AxisDirection::Positive),
    );
    let swap = input.add_button("swap jump key");
    input.bind(swap, Key::Tab);

    let mut events = Vec::new();
    let mut tick_count: u64 = 0;
    let mut next_tick = Instant::now();
    let mut last_move = None;
    loop {
        platform.poll_events(&mut events);
        for event in &events {
            if let Event::Quit
            | Event::CloseRequested { .. }
            | Event::KeyPressed {
                key: Key::Escape, ..
            } = event
            {
                return Ok(());
            }
        }
        input.update(&events);

        if input.frame().just_pressed(swap) {
            let (from, to) = if input.bindings(jump).contains(&Key::Space.into()) {
                (Key::Space, Key::Enter)
            } else {
                (Key::Enter, Key::Space)
            };
            input.unbind(jump, from);
            input.bind(jump, to);
            println!("jump: {:?}", input.bindings(jump));
        }

        while next_tick <= Instant::now() {
            next_tick += TICK;
            tick_count += 1;
            let tick = input.sample_tick();
            for (name, action) in [("jump", jump), ("attack", attack)] {
                let state = tick.button(action);
                if state.just_pressed() || state.just_released() {
                    println!(
                        "tick {tick_count}: {name} pressed {}, just pressed {}, just released {}",
                        state.pressed(),
                        state.just_pressed(),
                        state.just_released()
                    );
                }
            }
            let direction = tick.axis_2d(movement);
            if last_move != Some(direction) {
                println!("tick {tick_count}: move {direction}");
                last_move = Some(direction);
            }
        }
        std::thread::sleep(FRAME);
    }
}
