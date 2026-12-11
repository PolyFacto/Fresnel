//! What is drawn flat over the frame, in the window's pixels: text in the engine's bitmap font, and filled
//! rectangles, as sprite instances, drawn by a [`HudPass`]. The profiling overlay and the game's
//! [`ScreenText`](crate::ScreenText) draw through it.
//!
//! Positions and sizes are given in pixels of the font, from the window's top-left corner, y going down; the
//! HUD multiplies them by its scale, a whole number of window pixels per font pixel, so that text stays sharp.

mod font;
mod pass;

use fresnel_core::math::{Vec2, Vec3};

use crate::color::Color;
use crate::sprite::TextureRegion;
use crate::sprite_list::SpriteInstance;
use font::{GLYPH_HEIGHT, GLYPH_WIDTH};
pub(crate) use pass::HudPass;

/// Font pixels from a character's left edge to the next one's: the glyph and a column of space.
pub(crate) const CHAR_ADVANCE: f32 = (GLYPH_WIDTH + 1) as f32;
/// Font pixels from a line's top to the next one's: the glyph, its descender row included, and a row of space.
pub(crate) const LINE_HEIGHT: f32 = (GLYPH_HEIGHT + 1) as f32;

/// Window height, in pixels, per window pixel of a font pixel: text one font pixel per window pixel below 800
/// pixels, two from 800 (the Steam Deck) to 1199, five at 4K. The text takes the same share of the window at
/// every resolution, within a step.
const WINDOW_HEIGHT_PER_SCALE: u32 = 400;

/// Window pixels per font pixel for a window `height` pixels high: at least one.
pub(crate) fn scale_for(height: u32) -> u32 {
    (height / WINDOW_HEIGHT_PER_SCALE).max(1)
}

/// The quads of a frame of the overlay, in the order drawn: later ones cover earlier ones. Its buffer is kept
/// from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Hud {
    /// Window pixels per font pixel.
    scale: f32,
    instances: Vec<SpriteInstance>,
}

impl Hud {
    /// Starts a new frame, drawn at `scale` window pixels per font pixel: removes the previous frame's quads.
    pub(crate) fn begin(&mut self, scale: u32) {
        self.instances.clear();
        self.set_scale(scale);
    }

    /// Draws what follows at `scale` window pixels per font pixel.
    pub(crate) fn set_scale(&mut self, scale: u32) {
        self.scale = scale as f32;
    }

    /// The quads to draw, as the sprite shader reads them.
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// Fills the rectangle of `size` whose top-left corner is `at` with `color`.
    #[cfg(feature = "profiling")]
    pub(crate) fn fill(&mut self, at: Vec2, size: Vec2, color: Color) {
        self.quad(at, size, font::solid(), color);
    }

    /// Shades the rectangle of `size` whose top-left corner is `at` with `color`, translucent: what is behind
    /// it shows through.
    #[cfg(feature = "profiling")]
    pub(crate) fn shade(&mut self, at: Vec2, size: Vec2, color: Color) {
        self.quad(at, size, font::translucent(), color);
    }

    /// Writes `text` in `color` from `at`, the top-left corner of its first character, on one line; returns
    /// where the next character would go. Characters the font lacks show as `?`.
    pub(crate) fn text(&mut self, at: Vec2, text: &str, color: Color) -> Vec2 {
        let glyph_size = Vec2::new(GLYPH_WIDTH as f32, GLYPH_HEIGHT as f32);
        let mut cursor = at;
        for character in text.chars() {
            if character != ' ' {
                self.quad(cursor, glyph_size, font::glyph(character), color);
            }
            cursor.x += CHAR_ADVANCE;
        }
        cursor
    }

    /// A quad showing `region` of the font's atlas tinted `color`, `size` font pixels wide and high, its top-left
    /// corner at `at`; on whole window pixels.
    fn quad(&mut self, at: Vec2, size: Vec2, region: TextureRegion, color: Color) {
        let top_left = (at * self.scale).round();
        let size = (size * self.scale).round();
        self.instances.push(SpriteInstance {
            // Quads grow up the screen from their anchor: the bottom-left corner, y going down.
            position: Vec3::new(top_left.x, top_left.y + size.y, 0.0),
            tint: color.into(),
            size,
            anchor: Vec2::ZERO,
            region_min: region.min,
            region_max: region.max,
            // Flat on the screen.
            depth_range_m: Vec2::ZERO,
            emission_nits: 0.0,
            // Still on the screen.
            motion: Vec3::ZERO,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = Color::WHITE;

    #[test]
    fn text_grows_with_the_window_in_whole_steps() {
        assert_eq!(scale_for(0), 1);
        assert_eq!(scale_for(720), 1);
        assert_eq!(scale_for(800), 2);
        assert_eq!(scale_for(1080), 2);
        assert_eq!(scale_for(1440), 3);
        assert_eq!(scale_for(2160), 5);
    }

    #[test]
    fn characters_follow_each_other_and_spaces_draw_nothing() {
        let mut hud = Hud::default();
        hud.begin(2);
        let end = hud.text(Vec2::new(10.0, 20.0), "a b", WHITE);
        assert_eq!(end, Vec2::new(10.0 + 3.0 * CHAR_ADVANCE, 20.0));
        let lefts: Vec<f32> = hud.instances().iter().map(|quad| quad.position.x).collect();
        assert_eq!(lefts, [20.0, 20.0 + 4.0 * CHAR_ADVANCE]);
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn quads_cover_whole_window_pixels_from_their_top_left_corner() {
        let mut hud = Hud::default();
        hud.begin(3);
        hud.fill(Vec2::new(1.0, 2.0), Vec2::new(4.5, 10.0), WHITE);
        let quad = hud.instances()[0];
        // Top-left at (3, 6) window pixels, 13.5 rounded to 14 wide, 30 high: the bottom edge is at 36.
        assert_eq!(quad.position, Vec3::new(3.0, 36.0, 0.0));
        assert_eq!(quad.size, Vec2::new(14.0, 30.0));
        assert_eq!(quad.anchor, Vec2::ZERO);
    }

    #[test]
    fn a_new_frame_starts_empty() {
        let mut hud = Hud::default();
        hud.begin(1);
        hud.text(Vec2::ZERO, "a", WHITE);
        hud.begin(1);
        assert!(hud.instances().is_empty());
    }
}
