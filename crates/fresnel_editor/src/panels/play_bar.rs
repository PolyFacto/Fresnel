//! The play bar, after the menus: Play and Stop (Ctrl+P), Pause (Ctrl+Shift+P), one tick forward (Ctrl+Alt+P), the
//! game's speed, the volume of its sounds, and the scene view maximized while playing (ADR 0068).

use egui::{Button, ComboBox, Key, KeyboardShortcut, Modifiers, Slider, Ui};

use super::{Action, PanelState, PlayState};
use crate::document::DocumentKind;
use crate::play::{PlayControls, Speed};

/// Plays the open scene, or stops the game.
const PLAY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::P);
/// Pauses the game, or lets it go on.
const PAUSE: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::P);
/// Runs one tick of the game, paused.
const STEP: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), Key::P);
/// Width of the volume's slider, in points.
const VOLUME_WIDTH: f32 = 80.0;

/// Shows the play bar in `ui`, the menu bar's row: changes `controls`, and asks for Play and Stop in `actions`.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    controls: &mut PlayControls,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        let is_playing = state.is_playing();
        let play = if is_playing {
            Button::new("Stop").selected(true)
        } else {
            Button::new("Play")
        };
        let response = ui
            .add_enabled(can_toggle(state), play)
            .on_hover_text("Ctrl+P")
            .on_disabled_hover_text(why_not_playable(state));
        if response.clicked() {
            actions.push(toggle(state.play));
        }
        ui.toggle_value(&mut controls.is_paused, "Pause")
            .on_hover_text("Ctrl+Shift+P: the game's time stands still, its sounds are muted");
        if ui
            .add_enabled(is_playing, Button::new("Step"))
            .on_hover_text("Ctrl+Alt+P: one tick of the game, paused")
            .clicked()
        {
            controls.step();
        }
        ComboBox::from_id_salt("editor.play.speed")
            .selected_text(controls.speed.name())
            .width(0.0)
            .show_ui(ui, |ui| {
                for speed in Speed::ALL {
                    ui.selectable_value(&mut controls.speed, speed, speed.name());
                }
            })
            .response
            .on_hover_text("The game's speed");
        ui.spacing_mut().slider_width = VOLUME_WIDTH;
        ui.add(
            Slider::new(&mut controls.volume, 0.0..=1.0)
                .show_value(false)
                .text("Volume"),
        )
        .on_hover_text("The volume of the game's sounds");
        ui.toggle_value(&mut controls.is_maximized, "Maximize")
            .on_hover_text("The scene view takes the panels' room while the game plays");
    });
}

/// Answers the play bar's shortcuts: Ctrl+P plays or stops, Ctrl+Shift+P pauses, Ctrl+Alt+P runs a tick.
pub(super) fn shortcuts(
    ui: &Ui,
    state: &PanelState<'_>,
    controls: &mut PlayControls,
    actions: &mut Vec<Action>,
) {
    // Ctrl+P also matches Ctrl+Shift+P and Ctrl+Alt+P: those first.
    ui.input_mut(|input| {
        if input.consume_shortcut(&STEP) {
            if state.is_playing() {
                controls.step();
            }
        } else if input.consume_shortcut(&PAUSE) {
            controls.is_paused = !controls.is_paused;
        } else if input.consume_shortcut(&PLAY) && can_toggle(state) {
            actions.push(toggle(state.play));
        }
    });
}

/// Whether Play, or Stop, can be asked for: the game stops whenever, a scene open plays if there is a game. A prefab
/// is not a level: it does not play.
fn can_toggle(state: &PanelState<'_>) -> bool {
    match state.play {
        PlayState::Playing => true,
        PlayState::Stopped => state.document.kind() == Some(DocumentKind::Scene),
        PlayState::NoGame => false,
    }
}

/// What Play, or Stop, asks for.
fn toggle(play: PlayState) -> Action {
    if play == PlayState::Playing {
        Action::Stop
    } else {
        Action::Play
    }
}

/// Why the open document cannot be played.
fn why_not_playable(state: &PanelState<'_>) -> &'static str {
    if state.play == PlayState::NoGame {
        "This editor's binary gives no game to play (EditorSettings::game)"
    } else if state.document.is_prefab() {
        "A prefab is not a level: open a scene to play"
    } else {
        "No scene open"
    }
}
