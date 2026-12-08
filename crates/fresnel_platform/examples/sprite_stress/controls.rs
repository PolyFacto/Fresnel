//! The demo's keys: the size of the horde, the measurement series, VSync and the camera.
//!
//! The presentation reads them once per frame, like a menu would; a new size of horde reaches the simulation as
//! a command, through the input schedule, like any order of the player.

use fresnel_app::InputCommands;
use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::FramePacing;

use crate::horde::SpawnHorde;
use crate::measure::Series;
use crate::scene::View;

/// The sizes of horde keys 1 to 5 order, with their actions.
const HORDE_SIZES: [(KeyCode, ButtonAction, u32); 5] = [
    (KeyCode::Digit1, ButtonAction::new("demo.horde_1k"), 1_000),
    (KeyCode::Digit2, ButtonAction::new("demo.horde_10k"), 10_000),
    (KeyCode::Digit3, ButtonAction::new("demo.horde_50k"), 50_000),
    (
        KeyCode::Digit4,
        ButtonAction::new("demo.horde_100k"),
        100_000,
    ),
    (
        KeyCode::Digit5,
        ButtonAction::new("demo.horde_200k"),
        200_000,
    ),
];
const MEASURE: ButtonAction = ButtonAction::new("demo.measure");
const SWITCH_VSYNC: ButtonAction = ButtonAction::new("demo.switch_vsync");
const SWITCH_VIEW: ButtonAction = ButtonAction::new("demo.switch_view");

/// The size of horde last asked for, which the input schedule sends to the next tick.
#[derive(Default)]
pub struct HordeOrder(Option<u32>);
impl Resource for HordeOrder {}

impl HordeOrder {
    /// Asks for a horde of `enemy_count` enemies, replacing the current one.
    pub fn order(&mut self, enemy_count: u32) {
        info!("horde: {enemy_count} enemies");
        self.0 = Some(enemy_count);
    }
}

/// The demo's keys: physical keys, the same on every keyboard layout.
pub fn bindings() -> Bindings {
    let mut bindings = Bindings::new();
    for (key, action, _) in HORDE_SIZES {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
    bindings.bind_button(MEASURE, ButtonInput::Key(KeyCode::KeyM));
    bindings.bind_button(SWITCH_VSYNC, ButtonInput::Key(KeyCode::KeyV));
    bindings.bind_button(SWITCH_VIEW, ButtonInput::Key(KeyCode::KeyC));
    bindings
}

/// Sends the horde asked for since the previous tick (input schedule).
pub fn send_order(mut order: ResMut<HordeOrder>, mut orders: ResMut<InputCommands<SpawnHorde>>) {
    if let Some(enemy_count) = order.0.take() {
        orders.send(SpawnHorde { enemy_count });
    }
}

/// Applies the keys pressed since the previous frame (presentation). Choosing a size of horde stops a
/// measurement series.
pub fn control(
    actions: Res<Actions>,
    mut order: ResMut<HordeOrder>,
    mut series: ResMut<Series>,
    mut pacing: ResMut<FramePacing>,
    mut view: ResMut<View>,
) {
    for (_, action, enemy_count) in HORDE_SIZES {
        if actions.just_pressed(action) {
            series.stop();
            order.order(enemy_count);
        }
    }
    if actions.just_pressed(MEASURE) {
        series.start();
    }
    if actions.just_pressed(SWITCH_VSYNC) {
        pacing.is_vsync_enabled = !pacing.is_vsync_enabled;
    }
    if actions.just_pressed(SWITCH_VIEW) {
        *view = view.switched();
    }
}
