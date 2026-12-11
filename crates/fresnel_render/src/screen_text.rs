//! Text over the frame, in the engine's bitmap font, until the game UI draws the games' text (ADR 0064).

use std::fmt::{Display, Write};
use std::ops::Range;

use fresnel_core::math::{UVec2, Vec2};
use fresnel_ecs::Resource;
use wgpu::{CommandEncoder, Device, Queue, TextureFormat, TextureView};

use crate::color::Color;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::hud::{CHAR_ADVANCE, Hud, HudPass, LINE_HEIGHT, scale_for};

/// The render pass drawing the screen text. Also its name in the GPU timings.
const TEXT_PASS: &str = "render.text";

/// Text drawn flat over the frame each frame, a resource the presentation fills: a game's score, a prompt, until
/// the game UI exists (`fresnel_ui`, with fonts, localization and layout).
///
/// It is the profiling overlay's bitmap font: printable ASCII only (other characters show as `?`), sharp at a
/// whole number of window pixels per font pixel, growing with the window in steps, as the overlay does. Each block of
/// text stays, and is drawn every frame, until [`clear`](Self::clear)ed: a system that writes changing text clears
/// it each frame first. Drawn after the frame's image and the debug lines, under the profiling overlay; not lit,
/// tonemapped nor smoothed.
///
/// ```
/// use fresnel_core::math::Vec2;
/// use fresnel_render::{Color, ScreenText, TextPlacement};
///
/// let mut text = ScreenText::new();
/// let top_left = TextPlacement {
///     anchor: Vec2::ZERO,
///     margin: 4.0,
///     size: 2,
/// };
/// let strokes = 3;
/// text.write(format_args!("Strokes {strokes}"), top_left, Color::WHITE);
/// ```
#[derive(Clone, Debug, Default)]
pub struct ScreenText {
    /// The text of every block, one after the other.
    text: String,
    blocks: Vec<TextBlock>,
}

impl Resource for ScreenText {}

/// Where a block of text stands on the screen, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPlacement {
    /// Which point of the window the block stands at, and which point of the block stands there, from (0, 0), the
    /// top-left corners, to (1, 1), the bottom-right ones: (0.5, 0) puts the middle of the block's top at the middle
    /// of the window's top edge. Each line is aligned in the block the same way: left, centered or right.
    pub anchor: Vec2,
    /// Font pixels kept between the block and the window's edges.
    pub margin: f32,
    /// Window pixels per font pixel, as a multiple of the profiling overlay's: 1 is its size, small; larger reads
    /// from afar. At least 1.
    pub size: u32,
}

/// A block of text: its part of the text, where it stands and its color.
#[derive(Clone, Debug)]
struct TextBlock {
    text: Range<usize>,
    placement: TextPlacement,
    color: Color,
}

impl ScreenText {
    /// No text.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a block of `text` placed at `placement`, in `color`: its lines are cut at each `\n`. Formatted in place,
    /// with `format_args!`, it allocates nothing once the resource has held as much text.
    pub fn write(&mut self, text: impl Display, placement: TextPlacement, color: Color) {
        let start = self.text.len();
        write!(self.text, "{text}").expect("writing to a string never fails");
        self.blocks.push(TextBlock {
            text: start..self.text.len(),
            placement,
            color,
        });
    }

    /// Removes every block, keeping the memory they used for the next ones.
    pub fn clear(&mut self) {
        self.text.clear();
        self.blocks.clear();
    }

    /// Lays the blocks out into `hud` for a window of `viewport` physical pixels.
    fn lay_out(&self, hud: &mut Hud, viewport: UVec2) {
        let base_scale = scale_for(viewport.y);
        for block in &self.blocks {
            let placement = block.placement;
            let scale = base_scale * placement.size.max(1);
            hud.set_scale(scale);
            let text = &self.text[block.text.clone()];
            let window = viewport.as_vec2() / scale as f32;
            let size = block_size(text);
            let top_left =
                placement.anchor * (window - size - 2.0 * placement.margin) + placement.margin;
            for (index, line) in text.lines().enumerate() {
                let indent = placement.anchor.x * (size.x - line_width(line));
                // Lossless: a few lines.
                let at = top_left + Vec2::new(indent, index as f32 * LINE_HEIGHT);
                hud.text(at, line, block.color);
            }
        }
    }
}

/// The size of the block `text`, in font pixels: its longest line across, its lines down, without the space after
/// the last character and below the last line.
fn block_size(text: &str) -> Vec2 {
    let width = text.lines().map(line_width).fold(0.0, f32::max);
    // Lossless: a few lines.
    let lines = text.lines().count() as f32;
    Vec2::new(width, (lines * LINE_HEIGHT - 1.0).max(0.0))
}

/// The width of `line`, in font pixels, without the space after its last character.
fn line_width(line: &str) -> f32 {
    // Lossless: a line's characters.
    (line.chars().count() as f32 * CHAR_ADVANCE - 1.0).max(0.0)
}

/// The screen text's quads and their pass.
pub(crate) struct TextLayer {
    hud: Hud,
    pass: HudPass,
}

impl TextLayer {
    /// The layer drawing into images of `format`, with a texture bound as `textures` bind theirs.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        textures: &GpuTextures,
    ) -> Self {
        Self {
            hud: Hud::default(),
            pass: HudPass::new(TEXT_PASS, device, queue, format, textures),
        }
    }

    /// Lays `text` out for a window of `viewport` physical pixels, and copies it to the GPU.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        viewport: UVec2,
        text: Option<&ScreenText>,
    ) {
        self.hud.begin(scale_for(viewport.y));
        if let Some(text) = text {
            text.lay_out(&mut self.hud, viewport);
        }
        self.pass
            .prepare(device, queue, viewport, self.hud.instances());
    }

    /// Records the pass drawing the text over `target`, timed by `timer`, if there is any; returns the draw calls
    /// made.
    pub(crate) fn draw(
        &self,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        timer: &mut GpuTimer,
    ) -> u32 {
        self.pass.draw(encoder, target, timer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::new(1.0, 0.0, 0.0);

    fn placed(anchor: Vec2) -> TextPlacement {
        TextPlacement {
            anchor,
            margin: 2.0,
            size: 1,
        }
    }

    /// The left edges and bottoms of the quads laid out for `text` in a window of 720 pixels (one window pixel
    /// per font pixel).
    fn quads(text: &ScreenText) -> Vec<Vec2> {
        let mut hud = Hud::default();
        hud.begin(1);
        text.lay_out(&mut hud, UVec2::new(1000, 720));
        hud.instances()
            .iter()
            .map(|quad| quad.position.truncate())
            .collect()
    }

    #[test]
    fn blocks_are_kept_until_cleared() {
        let mut text = ScreenText::new();
        text.write(format_args!("par {}", 3), placed(Vec2::ZERO), RED);
        text.write("strokes", placed(Vec2::ONE), RED);
        assert_eq!(&text.text[text.blocks[0].text.clone()], "par 3");
        assert_eq!(&text.text[text.blocks[1].text.clone()], "strokes");
        text.clear();
        assert!(text.blocks.is_empty() && text.text.is_empty());
    }

    #[test]
    fn a_block_in_the_top_left_corner_starts_at_its_margin() {
        let mut text = ScreenText::new();
        text.write("ab", placed(Vec2::ZERO), RED);
        let first = quads(&text)[0];
        // Quads stand on their bottom-left corner: the glyph's height below the margin.
        assert_eq!(first, Vec2::new(2.0, 2.0 + (LINE_HEIGHT - 1.0)));
    }

    #[test]
    fn a_block_in_the_bottom_right_corner_ends_at_its_margin() {
        let mut text = ScreenText::new();
        text.write("ab", placed(Vec2::ONE), RED);
        let last = quads(&text)[1];
        // "ab" is 11 font pixels wide: the second glyph starts 6 in, and ends 2 pixels from the right edge, as the
        // glyphs' bottom does from the bottom edge.
        assert_eq!(last.x, 1000.0 - 2.0 - 11.0 + CHAR_ADVANCE);
        assert_eq!(last.y, 720.0 - 2.0);
    }

    #[test]
    fn centered_lines_are_each_centered() {
        let mut text = ScreenText::new();
        text.write("abc\na", placed(Vec2::splat(0.5)), RED);
        let quads = quads(&text);
        let middle_of_abc = quads[1].x + (CHAR_ADVANCE - 1.0) / 2.0;
        let middle_of_a = quads[3].x + (CHAR_ADVANCE - 1.0) / 2.0;
        assert_eq!(middle_of_abc, middle_of_a);
        assert_eq!(quads[3].y - quads[0].y, LINE_HEIGHT);
    }

    #[test]
    fn larger_text_scales_its_font_pixels() {
        let mut text = ScreenText::new();
        text.write(
            "ab",
            TextPlacement {
                size: 3,
                ..placed(Vec2::ZERO)
            },
            RED,
        );
        let quads = quads(&text);
        assert_eq!(quads[1].x - quads[0].x, 3.0 * CHAR_ADVANCE);
    }
}
