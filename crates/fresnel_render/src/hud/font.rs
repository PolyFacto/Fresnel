//! The engine's bitmap font: printable ASCII, 5 pixels wide and 7 high (and a row below for descenders), embedded
//! in the binary, and the texture it is drawn from. Debug text, and the games' until their own UI draws their
//! text: game text comes with `fresnel_ui`.

use fresnel_core::math::Vec2;

use crate::sprite::TextureRegion;
use crate::texture::Texture;

/// Pixels across a glyph.
pub(crate) const GLYPH_WIDTH: u32 = 5;
/// Pixel rows of a glyph: 7 for capitals and digits, then one below them for descenders (g, j, p, q, y) and the
/// underscore.
pub(crate) const GLYPH_HEIGHT: u32 = 8;

/// The first character with a glyph: the space. The others follow in ASCII order, to the tilde.
const FIRST_CHAR: char = ' ';
/// The glyph drawn for characters the font lacks.
const UNKNOWN_CHAR: char = '?';

/// Glyphs of the printable ASCII characters, from the space to the tilde: each row from the top, its bits from
/// the left column (bit 4) to the right one (bit 0).
const GLYPHS: [[u8; GLYPH_HEIGHT as usize]; 95] = [
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // space
    [
        0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100, 0b00000,
    ], // !
    [
        0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // "
    [
        0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010, 0b00000,
    ], // #
    [
        0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100, 0b00000,
    ], // $
    [
        0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011, 0b00000,
    ], // %
    [
        0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101, 0b00000,
    ], // &
    [
        0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // '
    [
        0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00000,
    ], // (
    [
        0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000, 0b00000,
    ], // )
    [
        0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000, 0b00000,
    ], // *
    [
        0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000, 0b00000,
    ], // +
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
    ], // ,
    [
        0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // -
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00000,
    ], // .
    [
        0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000, 0b00000,
    ], // /
    [
        0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110, 0b00000,
    ], // 0
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110, 0b00000,
    ], // 1
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111, 0b00000,
    ], // 2
    [
        0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110, 0b00000,
    ], // 3
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010, 0b00000,
    ], // 4
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110, 0b00000,
    ], // 5
    [
        0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110, 0b00000,
    ], // 6
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00000,
    ], // 7
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110, 0b00000,
    ], // 8
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100, 0b00000,
    ], // 9
    [
        0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00100, 0b00000, 0b00000,
    ], // :
    [
        0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
    ], // ;
    [
        0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00000,
    ], // <
    [
        0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
    ], // =
    [
        0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000, 0b00000,
    ], // >
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100, 0b00000,
    ], // ?
    [
        0b01110, 0b10001, 0b00001, 0b01101, 0b10101, 0b10101, 0b01110, 0b00000,
    ], // @
    [
        0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0b00000,
    ], // A
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110, 0b00000,
    ], // B
    [
        0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110, 0b00000,
    ], // C
    [
        0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100, 0b00000,
    ], // D
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111, 0b00000,
    ], // E
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000, 0b00000,
    ], // F
    [
        0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111, 0b00000,
    ], // G
    [
        0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0b00000,
    ], // H
    [
        0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110, 0b00000,
    ], // I
    [
        0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100, 0b00000,
    ], // J
    [
        0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001, 0b00000,
    ], // K
    [
        0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111, 0b00000,
    ], // L
    [
        0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001, 0b00000,
    ], // M
    [
        0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b00000,
    ], // N
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
    ], // O
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000, 0b00000,
    ], // P
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101, 0b00000,
    ], // Q
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001, 0b00000,
    ], // R
    [
        0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110, 0b00000,
    ], // S
    [
        0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000,
    ], // T
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
    ], // U
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00000,
    ], // V
    [
        0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010, 0b00000,
    ], // W
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001, 0b00000,
    ], // X
    [
        0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00000,
    ], // Y
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111, 0b00000,
    ], // Z
    [
        0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110, 0b00000,
    ], // [
    [
        0b00000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00001, 0b00000, 0b00000,
    ], // backslash
    [
        0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110, 0b00000,
    ], // ]
    [
        0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // ^
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111,
    ], // _
    [
        0b01000, 0b00100, 0b00010, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
    ], // `
    [
        0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111, 0b00000,
    ], // a
    [
        0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b11110, 0b00000,
    ], // b
    [
        0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10001, 0b01110, 0b00000,
    ], // c
    [
        0b00001, 0b00001, 0b01101, 0b10011, 0b10001, 0b10001, 0b01111, 0b00000,
    ], // d
    [
        0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110, 0b00000,
    ], // e
    [
        0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000, 0b00000,
    ], // f
    [
        0b00000, 0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
    ], // g
    [
        0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001, 0b00000,
    ], // h
    [
        0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110, 0b00000,
    ], // i
    [
        0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
    ], // j
    [
        0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b00000,
    ], // k
    [
        0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110, 0b00000,
    ], // l
    [
        0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101, 0b00000,
    ], // m
    [
        0b00000, 0b00000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001, 0b00000,
    ], // n
    [
        0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
    ], // o
    [
        0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000,
    ], // p
    [
        0b00000, 0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001,
    ], // q
    [
        0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000, 0b00000,
    ], // r
    [
        0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110, 0b00000,
    ], // s
    [
        0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110, 0b00000,
    ], // t
    [
        0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101, 0b00000,
    ], // u
    [
        0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00000,
    ], // v
    [
        0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010, 0b00000,
    ], // w
    [
        0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b00000,
    ], // x
    [
        0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
    ], // y
    [
        0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111, 0b00000,
    ], // z
    [
        0b00010, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00010, 0b00000,
    ], // {
    [
        0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000,
    ], // |
    [
        0b01000, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b01000, 0b00000,
    ], // }
    [
        0b00000, 0b00000, 0b01000, 0b10101, 0b00010, 0b00000, 0b00000, 0b00000,
    ], // ~
];

/// Empty pixels between two cells of the atlas, so that a cell drawn never shows its neighbours.
const CELL_GAP: u32 = 1;
/// Pixels across a cell of the atlas, its gap included.
const CELL_WIDTH: u32 = GLYPH_WIDTH + CELL_GAP;
/// Pixel rows of a cell of the atlas, its gap included.
const CELL_HEIGHT: u32 = GLYPH_HEIGHT + CELL_GAP;
/// Cells on a row of the atlas.
const ATLAS_COLUMNS: u32 = 16;
/// The atlas's cell filled with opaque white, after the glyphs: rectangles of any color.
const SOLID_CELL: u32 = GLYPHS.len() as u32;
/// The atlas's cell filled with translucent white: the overlay's background, through which the game shows.
const TRANSLUCENT_CELL: u32 = SOLID_CELL + 1;
/// Cells of the atlas.
const CELLS: u32 = TRANSLUCENT_CELL + 1;
/// Opacity of the translucent cell, out of 255.
const TRANSLUCENT_ALPHA: u8 = 210;
/// Width and height of the atlas, in pixels.
const ATLAS_WIDTH: u32 = ATLAS_COLUMNS * CELL_WIDTH;
const ATLAS_HEIGHT: u32 = CELLS.div_ceil(ATLAS_COLUMNS) * CELL_HEIGHT;

/// The font's texture: each glyph in white on transparent, then a [`solid`] and a [`translucent`] cell. Draw
/// it with the nearest pixel, at a whole number of window pixels per font pixel, for sharp text.
pub(crate) fn atlas() -> Texture {
    Texture::from_fn(ATLAS_WIDTH, ATLAS_HEIGHT, atlas_pixel)
        .expect("the atlas is a few dozen pixels wide and high")
}

/// The region of [`atlas`] holding the glyph of `character`, or of `?` if the font lacks it.
pub(crate) fn glyph(character: char) -> TextureRegion {
    let index = u32::from(character).wrapping_sub(u32::from(FIRST_CHAR));
    let index = if index < SOLID_CELL {
        index
    } else {
        u32::from(UNKNOWN_CHAR) - u32::from(FIRST_CHAR)
    };
    cell_region(index)
}

/// The region of [`atlas`] filled with opaque white, to be tinted.
#[cfg(feature = "profiling")]
pub(crate) fn solid() -> TextureRegion {
    cell_region(SOLID_CELL)
}

/// The region of [`atlas`] filled with translucent white, to be tinted.
#[cfg(feature = "profiling")]
pub(crate) fn translucent() -> TextureRegion {
    cell_region(TRANSLUCENT_CELL)
}

/// The glyph part of cell `index`, as fractions of the atlas.
fn cell_region(index: u32) -> TextureRegion {
    let size = Vec2::new(ATLAS_WIDTH as f32, ATLAS_HEIGHT as f32);
    let min = Vec2::new(
        (index % ATLAS_COLUMNS * CELL_WIDTH) as f32,
        (index / ATLAS_COLUMNS * CELL_HEIGHT) as f32,
    );
    let glyph = Vec2::new(GLYPH_WIDTH as f32, GLYPH_HEIGHT as f32);
    TextureRegion {
        min: min / size,
        max: (min + glyph) / size,
    }
}

/// The pixel of the atlas at (`x`, `y`): white, opaque where a cell is filled, transparent elsewhere.
fn atlas_pixel(x: u32, y: u32) -> [u8; 4] {
    const WHITE: u8 = u8::MAX;
    let cell = y / CELL_HEIGHT * ATLAS_COLUMNS + x / CELL_WIDTH;
    let (column, row) = (x % CELL_WIDTH, y % CELL_HEIGHT);
    let alpha = if column >= GLYPH_WIDTH || row >= GLYPH_HEIGHT {
        0
    } else if cell == SOLID_CELL {
        u8::MAX
    } else if cell == TRANSLUCENT_CELL {
        TRANSLUCENT_ALPHA
    } else if let Some(rows) = GLYPHS.get(cell as usize) {
        let bit = GLYPH_WIDTH - 1 - column;
        if rows[row as usize] >> bit & 1 == 1 {
            u8::MAX
        } else {
            0
        }
    } else {
        0
    };
    [WHITE, WHITE, WHITE, alpha]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The pixels of `region` in the atlas, row after row, as their alpha.
    fn pixels(region: TextureRegion) -> Vec<u8> {
        let x0 = (region.min.x * ATLAS_WIDTH as f32).round() as u32;
        let y0 = (region.min.y * ATLAS_HEIGHT as f32).round() as u32;
        (0..GLYPH_HEIGHT)
            .flat_map(|row| (0..GLYPH_WIDTH).map(move |column| (x0 + column, y0 + row)))
            .map(|(x, y)| atlas_pixel(x, y)[3])
            .collect()
    }

    #[test]
    fn glyph_rows_are_five_pixels_wide() {
        for rows in GLYPHS {
            assert!(rows.iter().all(|row| row >> GLYPH_WIDTH == 0));
        }
    }

    #[test]
    fn every_printable_character_has_its_own_glyph() {
        let printable = ' '..='~';
        assert_eq!(printable.clone().count(), GLYPHS.len());
        let distinct: HashSet<Vec<u8>> = printable.map(|c| pixels(glyph(c))).collect();
        assert_eq!(distinct.len(), GLYPHS.len());
    }

    #[test]
    fn glyphs_are_drawn_from_the_top_left() {
        // `L`: the left column, then the bottom row of capitals.
        let l = pixels(glyph('L'));
        let filled = |column: u32, row: u32| l[(row * GLYPH_WIDTH + column) as usize] == u8::MAX;
        assert!((0..7).all(|row| filled(0, row)));
        assert!((1..5).all(|column| filled(column, 6) && !filled(column, 0)));
    }

    #[test]
    fn characters_without_a_glyph_show_a_question_mark() {
        for character in ['é', '\n', '\u{7f}', '漢'] {
            assert_eq!(glyph(character), glyph('?'));
        }
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn the_solid_and_translucent_cells_are_filled() {
        assert!(pixels(solid()).iter().all(|&alpha| alpha == u8::MAX));
        assert!(
            pixels(translucent())
                .iter()
                .all(|&alpha| alpha == TRANSLUCENT_ALPHA)
        );
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn cells_are_separated_by_transparent_pixels() {
        let solid = solid();
        let x = (solid.max.x * ATLAS_WIDTH as f32).round() as u32;
        let y = (solid.min.y * ATLAS_HEIGHT as f32).round() as u32;
        assert_eq!(atlas_pixel(x, y)[3], 0);
        assert!(atlas().width() == ATLAS_WIDTH && atlas().height() == ATLAS_HEIGHT);
    }
}
