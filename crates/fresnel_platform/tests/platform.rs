//! Tests of the platform on a real SDL, without a display.
//!
//! SDL runs with its offscreen video driver, which opens windows in memory, and the gamepads are
//! virtual ones that the test plugs in and out. SDL must stay on the thread that started it, so
//! this test has its own `main` instead of the test harness, which runs each test on a new thread.

use std::thread;
use std::time::{Duration, Instant};

use fresnel_platform::{
    Event, GamepadAxis, GamepadButton, GamepadId, Platform, Window, WindowConfig,
};
use sdl3::gamepad::{Axis, Button};
use sdl3::joystick::{JoystickType, VirtualJoystickDescription};

/// How long to wait for an event before failing: SDL may need a few pumps to report a device.
const EVENT_TIMEOUT: Duration = Duration::from_secs(5);
/// The pause between two pumps while waiting for an event.
const PUMP_INTERVAL: Duration = Duration::from_millis(10);

/// A test: its name, and the function that runs it.
type Test = (&'static str, fn(&mut Context));

/// What each test receives: the platform under test, and SDL to act as the player would.
struct Context {
    platform: Platform,
    sdl: sdl3::Sdl,
    events: Vec<Event>,
}

impl Context {
    /// Pumps the events until one matches `wanted`, and returns it.
    fn wait_for(&mut self, what: &str, wanted: impl Fn(&Event) -> bool) -> Event {
        let start = Instant::now();
        while start.elapsed() < EVENT_TIMEOUT {
            self.platform.poll_events(&mut self.events);
            if let Some(event) = self.events.iter().find(|event| wanted(event)) {
                return *event;
            }
            thread::sleep(PUMP_INTERVAL);
        }
        panic!("no event for {what} within {EVENT_TIMEOUT:?}");
    }

    fn open_window(&self, width: u32, height: u32) -> Window {
        self.platform
            .create_window(&WindowConfig::new("fresnel_platform test", width, height))
            .expect("the offscreen driver opens windows")
    }
}

/// The window systems SDL must be built with: the platforms the engine targets.
#[cfg(target_os = "windows")]
const TARGET_VIDEO_DRIVERS: &[&str] = &["windows"];
#[cfg(target_os = "linux")]
const TARGET_VIDEO_DRIVERS: &[&str] = &["x11", "wayland"];

fn sdl_supports_the_target_window_systems(_context: &mut Context) {
    let drivers: Vec<&str> = sdl3::video::drivers().collect();
    for driver in TARGET_VIDEO_DRIVERS {
        assert!(
            drivers.contains(driver),
            "SDL is built without the {driver} video driver, only {drivers:?}: install the              packages listed in docs/engine/procedures/platform.md, then run `cargo clean -p              sdl3-sys`"
        );
    }
}

fn window_opens_with_its_size(context: &mut Context) {
    let window = context.open_window(640, 360);
    assert_eq!(window.size(), (640, 360));
    let (width, height) = window.size_in_pixels();
    assert!(width > 0 && height > 0);
}

fn window_resizes(context: &mut Context) {
    let mut window = context.open_window(640, 360);
    let id = window.id();
    window.set_size(800, 600).expect("the window resizes");
    let event = context.wait_for(
        "the new size",
        |event| matches!(event, Event::Resized { window, .. } if *window == id),
    );
    assert_eq!(
        event,
        Event::Resized {
            window: id,
            width: 800,
            height: 600
        }
    );
    assert_eq!(window.size(), (800, 600));
}

fn windows_close_and_reopen(context: &mut Context) {
    let first = context.open_window(320, 180);
    let second = context.open_window(320, 180);
    assert_ne!(first.id(), second.id());
    drop(first);
    drop(second);
    let third = context.open_window(320, 180);
    assert_eq!(third.size(), (320, 180));
}

fn window_exposes_its_handles(context: &mut Context) {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

    let window = context.open_window(320, 180);
    // The offscreen driver has no native window: asking its handles fails instead of giving
    // invalid ones. The handles of a native window are checked by the example, on a display.
    assert!(window.window_handle().is_err());
    assert!(window.display_handle().is_err());
}

fn gamepad_plugs_in_and_out(context: &mut Context) {
    let joysticks = context.sdl.joystick().expect("SDL opens its joysticks");
    let description = VirtualJoystickDescription::new()
        .name("fresnel virtual gamepad")
        .joystick_type(JoystickType::Gamepad)
        .with_buttons([Button::South, Button::East])
        .with_axes([Axis::LeftX, Axis::TriggerRight]);
    let connection = joysticks
        .attach_virtual_joystick(description)
        .expect("SDL plugs in a virtual gamepad");

    let Event::GamepadAdded { gamepad, .. } = context.wait_for("the gamepad plugged in", |event| {
        matches!(event, Event::GamepadAdded { .. })
    }) else {
        unreachable!("wait_for returns the event it matched");
    };

    let device = joysticks
        .open(connection.id())
        .expect("the virtual gamepad opens");
    let south = u32::from(u8::from(Button::South));
    device
        .set_virtual_button(south, true)
        .expect("the button is pressed");
    let pressed = context.wait_for("the button pressed", |event| {
        matches!(event, Event::GamepadButtonPressed { .. })
    });
    assert_eq!(
        pressed,
        Event::GamepadButtonPressed {
            gamepad,
            button: GamepadButton::South
        }
    );
    device
        .set_virtual_button(south, false)
        .expect("the button is released");
    context.wait_for("the button released", |event| {
        *event
            == Event::GamepadButtonReleased {
                gamepad,
                button: GamepadButton::South,
            }
    });

    let left_x = u32::from(u8::from(Axis::LeftX));
    device
        .set_virtual_axis(left_x, i16::MIN)
        .expect("the stick moves");
    context.wait_for("the stick moved", |event| {
        *event
            == Event::GamepadAxisMoved {
                gamepad,
                axis: GamepadAxis::LeftX,
                value: -1.0,
            }
    });

    drop(device);
    drop(connection);
    context.wait_for("the gamepad unplugged", |event| {
        *event == Event::GamepadRemoved { gamepad }
    });

    replugged_gamepad_gets_a_new_id(context, &joysticks, gamepad);
}

fn replugged_gamepad_gets_a_new_id(
    context: &mut Context,
    joysticks: &sdl3::JoystickSubsystem,
    old: GamepadId,
) {
    let description = VirtualJoystickDescription::new()
        .joystick_type(JoystickType::Gamepad)
        .with_button(Button::South);
    let _connection = joysticks
        .attach_virtual_joystick(description)
        .expect("SDL plugs in a virtual gamepad");
    let event = context.wait_for("the gamepad plugged in again", |event| {
        matches!(event, Event::GamepadAdded { .. })
    });
    assert!(matches!(event, Event::GamepadAdded { gamepad, .. } if gamepad != old));
}

fn main() {
    // The hint must be set before SDL starts its video subsystem.
    assert!(sdl3::hint::set("SDL_VIDEO_DRIVER", "offscreen"));
    let platform = Platform::new().expect("SDL starts with the offscreen driver");
    let sdl = sdl3::init().expect("SDL is already started");
    let mut context = Context {
        platform,
        sdl,
        events: Vec::new(),
    };

    let tests: [Test; 6] = [
        (
            "sdl_supports_the_target_window_systems",
            sdl_supports_the_target_window_systems,
        ),
        ("window_opens_with_its_size", window_opens_with_its_size),
        ("window_resizes", window_resizes),
        ("windows_close_and_reopen", windows_close_and_reopen),
        ("window_exposes_its_handles", window_exposes_its_handles),
        ("gamepad_plugs_in_and_out", gamepad_plugs_in_and_out),
    ];
    println!("\nrunning {} tests", tests.len());
    for (name, test) in tests {
        test(&mut context);
        println!("test {name} ... ok");
    }
    println!("\ntest result: ok. {} passed\n", tests.len());
}
