//! The demo's keys: the number of sparks, light culling on or off, the measurement series and VSync.
//!
//! The presentation reads them once per frame; a new number of sparks reaches the simulation as a command,
//! through the input schedule, like any order of the player.

use fresnel_app::InputCommands;
use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::FramePacing;
use fresnel_render::{AntiAliasing, Bloom, LightCulling};

use crate::measure::{Series, Settings};
use crate::sparks::SpawnSparks;

/// The numbers of sparks keys 1 to 5 order, with their actions.
pub const SPARK_COUNTS: [(KeyCode, ButtonAction, u32); 5] = [
    (KeyCode::Digit1, ButtonAction::new("demo.sparks_256"), 256),
    (KeyCode::Digit2, ButtonAction::new("demo.sparks_1k"), 1_024),
    (KeyCode::Digit3, ButtonAction::new("demo.sparks_4k"), 4_096),
    (
        KeyCode::Digit4,
        ButtonAction::new("demo.sparks_16k"),
        16_384,
    ),
    (
        KeyCode::Digit5,
        ButtonAction::new("demo.sparks_64k"),
        65_536,
    ),
];
const SWITCH_CULLING: ButtonAction = ButtonAction::new("demo.switch_culling");
const MEASURE: ButtonAction = ButtonAction::new("demo.measure");
const SWITCH_VSYNC: ButtonAction = ButtonAction::new("demo.switch_vsync");

/// The number of sparks last asked for, which the input schedule sends to the next tick.
#[derive(Default)]
pub struct SparkOrder(Option<u32>);
impl Resource for SparkOrder {}

impl SparkOrder {
    /// Asks for `count` sparks, replacing the current ones.
    pub fn order(&mut self, count: u32) {
        info!("{count} sparks");
        self.0 = Some(count);
    }
}

/// The demo's keys: physical keys, the same on every keyboard layout.
pub fn bindings() -> Bindings {
    let mut bindings = Bindings::new();
    for (key, action, _) in SPARK_COUNTS {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
    bindings.bind_button(SWITCH_CULLING, ButtonInput::Key(KeyCode::KeyU));
    bindings.bind_button(MEASURE, ButtonInput::Key(KeyCode::KeyM));
    bindings.bind_button(SWITCH_VSYNC, ButtonInput::Key(KeyCode::KeyV));
    bindings
}

/// Sends the sparks asked for since the previous tick (input schedule).
pub fn send_order(mut order: ResMut<SparkOrder>, mut orders: ResMut<InputCommands<SpawnSparks>>) {
    if let Some(count) = order.0.take() {
        orders.send(SpawnSparks { count });
    }
}

/// Applies the keys pressed since the previous frame (presentation). Choosing a number of sparks or switching
/// the culling stops a measurement series.
pub fn control(
    actions: Res<Actions>,
    mut order: ResMut<SparkOrder>,
    mut culling: ResMut<LightCulling>,
    mut bloom: ResMut<Bloom>,
    mut anti_aliasing: ResMut<AntiAliasing>,
    mut series: ResMut<Series>,
    mut pacing: ResMut<FramePacing>,
) {
    let mut settings = Settings {
        culling: &mut culling,
        bloom: &mut bloom,
        anti_aliasing: &mut anti_aliasing,
    };
    for (_, action, count) in SPARK_COUNTS {
        if actions.just_pressed(action) {
            series.stop(&mut settings);
            order.order(count);
        }
    }
    if actions.just_pressed(SWITCH_CULLING) {
        series.stop(&mut settings);
        settings.culling.is_enabled = !settings.culling.is_enabled;
        info!(
            "light culling {}",
            if settings.culling.is_enabled {
                "on: each pixel pays for its tile's lights"
            } else {
                "off: each pixel pays for every light"
            }
        );
    }
    if actions.just_pressed(MEASURE) {
        series.start();
    }
    if actions.just_pressed(SWITCH_VSYNC) {
        pacing.is_vsync_enabled = !pacing.is_vsync_enabled;
    }
}
