//! The status bar: the open scene, marked while it has unsaved changes, whether the game plays, and the frame time.

use egui::Ui;

use super::PanelState;
use crate::play::{PlayControls, Speed};

/// What follows the name of a scene with unsaved changes, in the status bar and the window's title.
pub(crate) const UNSAVED_MARK: &str = "•";

/// The share of the newest frame in the frame time shown: the rest is the previous frames', so that the number
/// stays readable.
const NEWEST_FRAME_WEIGHT: f32 = 0.05;
/// Milliseconds in a second.
const MILLIS_PER_SEC: f32 = 1000.0;

/// The frame time shown, smoothed over the last frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FrameRate {
    /// In seconds; zero before the first frame.
    smoothed_secs: f32,
}

impl FrameRate {
    /// Adds a frame that lasted `frame_secs`.
    pub(crate) fn record(&mut self, frame_secs: f32) {
        self.smoothed_secs = if self.smoothed_secs == 0.0 {
            frame_secs
        } else {
            self.smoothed_secs + (frame_secs - self.smoothed_secs) * NEWEST_FRAME_WEIGHT
        };
    }

    /// Frames per second, at the smoothed frame time; `None` before a frame that lasted.
    fn per_second(self) -> Option<f32> {
        (self.smoothed_secs > 0.0).then(|| 1.0 / self.smoothed_secs)
    }
}

/// Shows the status bar in `ui`, the game played as `controls` say.
pub(super) fn show(ui: &mut Ui, state: &PanelState<'_>, controls: &PlayControls) {
    ui.horizontal(|ui| {
        match state.document.scene() {
            Some((_, path)) if state.history.is_dirty() => ui
                .label(format!("{path} {UNSAVED_MARK}"))
                .on_hover_text("Unsaved changes: Ctrl+S saves them"),
            Some((_, path)) => ui.label(path.as_str()),
            None => ui.weak("No scene open"),
        };
        if state.is_playing() {
            ui.separator();
            let shown = if controls.is_paused {
                "Paused".to_owned()
            } else if controls.speed == Speed::Full {
                "Playing".to_owned()
            } else {
                format!("Playing at {}", controls.speed.name())
            };
            ui.colored_label(ui.visuals().selection.bg_fill, shown);
        }
        ui.separator();
        if let Some(per_second) = state.frame_rate.per_second() {
            ui.label(format!(
                "{:.1} ms ({per_second:.0} FPS)",
                state.frame_rate.smoothed_secs * MILLIS_PER_SEC
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Largest rounding error accepted, in seconds.
    const TOLERANCE: f32 = 1e-6;

    #[test]
    fn the_first_frame_is_shown_as_it_is_then_frames_are_smoothed() {
        let mut rate = FrameRate::default();
        assert_eq!(rate.per_second(), None);
        rate.record(0.02);
        assert_eq!(rate.smoothed_secs, 0.02);
        rate.record(0.04);
        assert!((rate.smoothed_secs - (0.02 + 0.02 * NEWEST_FRAME_WEIGHT)).abs() < TOLERANCE);
    }

    #[test]
    fn a_steady_frame_time_is_reached() {
        let mut rate = FrameRate::default();
        rate.record(0.1);
        for _ in 0..1000 {
            rate.record(0.01);
        }
        let per_second = rate.per_second().expect("frames lasted");
        assert!((per_second - 100.0).abs() < 0.01);
    }
}
