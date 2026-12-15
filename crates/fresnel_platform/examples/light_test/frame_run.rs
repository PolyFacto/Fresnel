//! Runs of frames for the steadiness measurement (docs/architecture/rendering.md#steadiness): `--capture-run=<view>`
//! shows a view, lets the frames settle, saves [`RUN_FRAMES`] frames [`CAPTURE_INTERVAL`] frames apart into
//! `run/000.png`, `run/001.png`, ... of the output, then quits. Nothing moves in the scene, so a steady renderer
//! gives the same frame every time; `fresnel_tools steadiness` counts the pixels that vary.
//!
//! With `--pan-px=<pixels>`, the camera pans to the right all along, evenly, by that many pixels from a capture to
//! the next: the frames then show the same picture moved, which the tool moves back. By whole pixels, exactly; with
//! a fraction (`--pan-px=1.25`: a drift), the captures also see the picture between two pixels.

use std::fs;
use std::path::Path;

use fresnel_core::math::Vec2;
use fresnel_core::{error, info};
use fresnel_ecs::World;
use fresnel_platform::HostFlow;
use fresnel_render::{Camera, Renderer, Texture};
use winit::window::Window;

use crate::capture::Captures;
use crate::switchboard::Switchboard;

/// The command line's options: the view to capture a run of, numbered from 1 as `--capture-all` numbers its
/// captures, and the pixels the camera pans between two captures. Each is followed by `=` and its value.
pub const CAPTURE_RUN_OPTION: &str = "--capture-run";
pub const PAN_OPTION: &str = "--pan-px";
/// The directory of a run's frames, in the output.
const RUN_DIRECTORY: &str = "run";
/// Frames a run captures.
const RUN_FRAMES: u32 = 32;
/// Frames drawn from a capture to the next: not a multiple of the eight positions of the temporal anti-aliasing's
/// jitter, so that the captures see every one of them.
const CAPTURE_INTERVAL: u32 = 7;
/// Captures' intervals drawn before the first capture, 301 frames: the temporal anti-aliasing's and the shadows'
/// histories settle, the camera already panning as it does between the captures.
const SETTLE_INTERVALS: u32 = 43;

/// A run of frames to capture, and where it stands.
#[derive(Debug)]
pub struct FrameRun {
    /// The index of the view (`Switchboard::select_view`).
    view: usize,
    /// Pixels the camera pans to the right from a capture to the next.
    pan_px: f32,
    is_view_selected: bool,
    /// Frames drawn since the view was selected.
    drawn: u32,
    /// Captures asked of the renderer, and captures it sent back.
    asked: u32,
    taken: u32,
    /// Whether the run is over: every frame is captured, or one could not be.
    is_over: bool,
}

/// The frame a run is about to draw.
struct NextFrame {
    /// Pixels the camera is panned to the right in it.
    panned_px: f32,
    is_captured: bool,
}

impl FrameRun {
    /// The run of the view numbered `view_number`, from 1, the camera panning `pan_px` pixels between two captures.
    pub fn new(view_number: usize, pan_px: f32) -> Self {
        Self {
            view: view_number.saturating_sub(1),
            pan_px,
            is_view_selected: false,
            drawn: 0,
            asked: 0,
            taken: 0,
            is_over: false,
        }
    }

    /// Shows the run's view on `board`, once.
    pub fn select_view(&mut self, board: &mut Switchboard) {
        if !self.is_view_selected {
            board.select_view(self.view);
            info!(
                "capturing a run of {RUN_FRAMES} frames of `{}`: the frames settle",
                board.view_slug()
            );
            self.is_view_selected = true;
        }
    }

    /// Counts the frame about to be drawn; `None` until the view is selected, and once the run is over.
    fn next_frame(&mut self) -> Option<NextFrame> {
        if !self.is_view_selected || self.is_over {
            return None;
        }
        let is_due = self.asked < RUN_FRAMES
            && self.drawn == (SETTLE_INTERVALS + self.asked) * CAPTURE_INTERVAL;
        if is_due && self.asked > self.taken {
            error!(
                "frame {} of the run did not come back within {CAPTURE_INTERVAL} frames: the captures would no \
                 longer be evenly apart",
                self.taken
            );
            self.is_over = true;
            return None;
        }
        let frame = NextFrame {
            panned_px: self.pan_px * self.drawn as f32 / CAPTURE_INTERVAL as f32,
            is_captured: is_due,
        };
        self.asked += u32::from(is_due);
        self.drawn += 1;
        Some(frame)
    }

    /// Writes `frame`, which the renderer sent back, into `directory`, emptied before the run's first frame.
    fn write(&mut self, directory: &Path, frame: &Texture) {
        if self.taken == 0 {
            // The frames of a former run: without them, this one's are the directory's only.
            let _ = fs::remove_dir_all(directory);
        }
        let path = directory.join(format!("{:03}.png", self.taken));
        let written = fs::create_dir_all(directory)
            .map_err(|error| error.to_string())
            .and_then(|()| frame.encode_png().map_err(|error| error.to_string()))
            .and_then(|png| fs::write(&path, png).map_err(|error| error.to_string()));
        self.taken += 1;
        match written {
            Ok(()) if self.taken == RUN_FRAMES => {
                info!(
                    "run captured: measure it with `cargo run -p fresnel_tools --release -- steadiness {} --pan-px {}`",
                    directory.display(),
                    self.pan_px
                );
                self.is_over = true;
            }
            Ok(()) => {}
            Err(problem) => {
                error!("cannot write the frame `{}`: {problem}", path.display());
                self.is_over = true;
            }
        }
    }
}

/// The run `world` holds, if the command line asked for one.
fn run_of(world: &mut World) -> Option<&mut FrameRun> {
    world.resource_mut::<Captures>()?.run.as_mut()
}

/// Draws a frame of the run `world` holds into `window`, the camera panned as the run says, and writes into
/// `output` the frame the renderer sends back; closes the window once the run is over.
pub fn render(
    window: &Window,
    world: &mut World,
    renderer: &mut Renderer,
    output: &Path,
) -> Result<HostFlow, fresnel_render::Error> {
    if let Some(frame) = run_of(world).and_then(FrameRun::next_frame) {
        if let Some(camera) = world.resource_mut::<Camera>() {
            let meters_per_px = camera.view_height / window.inner_size().height.max(1) as f32;
            let right = camera.angle.ground_direction(Vec2::X).extend(0.0);
            camera.target += right * (frame.panned_px * meters_per_px);
        }
        if frame.is_captured {
            renderer.capture_next_frame();
        }
    }
    renderer.render(world)?;
    let captured = renderer.take_captured_frame();
    let Some(run) = run_of(world) else {
        return Ok(HostFlow::Continue);
    };
    if let Some(frame) = captured {
        run.write(&output.join(RUN_DIRECTORY), &frame);
    }
    Ok(if run.is_over {
        HostFlow::Exit
    } else {
        HostFlow::Continue
    })
}
