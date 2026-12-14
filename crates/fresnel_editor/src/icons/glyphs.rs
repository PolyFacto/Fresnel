//! What each icon shows, drawn with shapes rather than a font's glyphs (egui's default fonts hold no symbols):
//! a bulb, a lamp's shade and its beam, a glowing panel, a sun, the sky over the ground, a dashed zone, banks of mist
//! for a volume, a splash for a decal, a page of script, a cross. Every glyph is drawn in a square
//! of half-side `size` around the icon's center; the proportions below are fractions of `size`.

use std::f32::consts::TAU;

use egui::{Color32, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

use super::Icon;

/// The width of the glyphs' lines, in points.
const LINE_WIDTH: f32 = 1.5;
/// The light of lamps and of the sun: warm. Their gizmos take it too.
pub(crate) const LIGHT_COLOR: Color32 = Color32::from_rgb(255, 214, 110);
/// The base of a bulb.
const BULB_BASE_COLOR: Color32 = Color32::from_rgb(170, 170, 170);
/// The sky of the ambient light.
const SKY_COLOR: Color32 = Color32::from_rgb(120, 160, 235);
/// The ground of the ambient light.
const GROUND_COLOR: Color32 = Color32::from_rgb(120, 100, 80);
/// The edge of a trigger zone. Its gizmo takes it too.
pub(crate) const TRIGGER_COLOR: Color32 = Color32::from_rgb(120, 220, 140);
/// A volume's mist: the cyan of the volumes' debug view (`fresnel_render`'s `volume_lines.rs`), sRGB-encoded. Its
/// gizmo and the volumes overlay take it too.
pub(crate) const VOLUME_COLOR: Color32 = Color32::from_rgb(90, 236, 255);
/// A decal's splash: a violet seen over stone, felt and the night. Its gizmo takes it too.
pub(crate) const DECAL_COLOR: Color32 = Color32::from_rgb(225, 140, 255);

/// A bulb's glass: its radius, and how far above the center it stands.
const BULB_RADIUS: f32 = 0.6;
const BULB_RISE: f32 = 0.2;
/// A bulb's base, under its glass: its width and height, and how far below the center its middle is.
const BULB_BASE_SIZE: egui::Vec2 = vec2(0.6, 0.4);
const BULB_BASE_DROP: f32 = 0.6;
/// A spot light's shade, its corners from its narrow top to its wide bottom; its beam goes on from its bottom,
/// widening to the glyph's edge.
const SHADE: [(f32, f32); 4] = [(-0.25, -0.9), (0.25, -0.9), (0.55, -0.25), (-0.55, -0.25)];
const BEAM: [(f32, f32); 4] = [(-0.55, -0.25), (0.55, -0.25), (0.95, 0.9), (-0.95, 0.9)];
/// How opaque a spot light's beam is: light, not matter.
const BEAM_OPACITY: f32 = 0.6;
/// An area light's panel: its top-left and bottom-right corners.
const PANEL: [(f32, f32); 2] = [(-0.9, -0.75), (0.9, 0.15)];
/// The rays under an area light's panel: where each one is across, and where they start and end downwards.
const PANEL_RAYS: [f32; 3] = [-0.6, 0.0, 0.6];
const PANEL_RAY_SPAN: (f32, f32) = (0.4, 0.9);
/// The sun's disc, and where its rays start; they end at the glyph's edge.
const SUN_RADIUS: f32 = 0.45;
const RAY_START: f32 = 0.65;
/// The sun's rays.
const SUN_RAYS: u16 = 8;
/// Segments of a half disc's arc.
const ARC_SEGMENTS: u16 = 12;
/// A zone's dashes and the gaps between them.
const DASH_LENGTH: f32 = 0.5;
const GAP_LENGTH: f32 = 0.25;
/// A volume's banks of mist: where each one is downwards, and where it starts and ends across.
const MIST_BANKS: [(f32, f32, f32); 3] = [(-0.5, -0.9, 0.5), (0.0, -0.5, 0.9), (0.5, -0.9, 0.3)];
/// A decal's splash: its middle's radius, then its drops, each where it is and its radius.
const SPLASH_RADIUS: f32 = 0.5;
const SPLASH_DROPS: [(f32, f32, f32); 4] = [
    (0.75, -0.45, 0.2),
    (-0.7, -0.55, 0.15),
    (-0.55, 0.7, 0.2),
    (0.6, 0.65, 0.15),
];
/// A page of script: its half-width (its half-height is the glyph's), and its lines' margin from its edges.
const PAGE_HALF_WIDTH: f32 = 0.75;
const PAGE_MARGIN: f32 = 0.3;
/// Lines written on a page of script.
const PAGE_LINES: u16 = 3;
/// The ring at the middle of a point's cross.
const POINT_RING_RADIUS: f32 = 0.5;

/// The shapes drawing `icon` in a square of half-side `size` around `center`.
pub(super) fn glyph(icon: Icon, center: Pos2, size: f32) -> Vec<Shape> {
    let stroke = |color| Stroke::new(LINE_WIDTH, color);
    match icon {
        Icon::Light => vec![
            Shape::circle_filled(
                center - vec2(0.0, BULB_RISE * size),
                BULB_RADIUS * size,
                LIGHT_COLOR,
            ),
            Shape::rect_filled(
                Rect::from_center_size(
                    center + vec2(0.0, BULB_BASE_DROP * size),
                    BULB_BASE_SIZE * size,
                ),
                0.0,
                BULB_BASE_COLOR,
            ),
        ],
        Icon::Spot => spot(center, size),
        Icon::Area => area(center, size),
        Icon::Sun => {
            let rays = (0..SUN_RAYS).map(|ray| {
                let angle = f32::from(ray) * TAU / f32::from(SUN_RAYS);
                let direction = vec2(angle.cos(), angle.sin());
                Shape::line_segment(
                    [
                        center + direction * RAY_START * size,
                        center + direction * size,
                    ],
                    stroke(LIGHT_COLOR),
                )
            });
            [Shape::circle_filled(center, SUN_RADIUS * size, LIGHT_COLOR)]
                .into_iter()
                .chain(rays)
                .collect()
        }
        Icon::Ambient => vec![
            half_disc(center, size, (SKY_COLOR, -1.0)),
            half_disc(center, size, (GROUND_COLOR, 1.0)),
        ],
        Icon::Trigger => {
            let corners = [
                (-1.0, -1.0),
                (1.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (-1.0, -1.0),
            ]
            .map(|(x, y)| center + vec2(x, y) * size);
            Shape::dashed_line(
                &corners,
                stroke(TRIGGER_COLOR),
                DASH_LENGTH * size,
                GAP_LENGTH * size,
            )
        }
        Icon::Volume => mist(center, size),
        Icon::Decal => splash(center, size),
        Icon::Script => {
            let page = Rect::from_center_size(center, vec2(PAGE_HALF_WIDTH, 1.0) * 2.0 * size);
            let written = page.shrink(PAGE_MARGIN * size);
            let lines = (0..PAGE_LINES).map(|line| {
                let y =
                    written.top() + written.height() * f32::from(line) / f32::from(PAGE_LINES - 1);
                Shape::line_segment(
                    [Pos2::new(written.left(), y), Pos2::new(written.right(), y)],
                    stroke(Color32::WHITE),
                )
            });
            [Shape::rect_stroke(
                page,
                0.0,
                stroke(Color32::WHITE),
                StrokeKind::Inside,
            )]
            .into_iter()
            .chain(lines)
            .collect()
        }
        Icon::Point => vec![
            Shape::line_segment(
                [center - vec2(size, 0.0), center + vec2(size, 0.0)],
                stroke(Color32::WHITE),
            ),
            Shape::line_segment(
                [center - vec2(0.0, size), center + vec2(0.0, size)],
                stroke(Color32::WHITE),
            ),
            Shape::circle_stroke(center, POINT_RING_RADIUS * size, stroke(Color32::WHITE)),
        ],
    }
}

/// A spot light's glyph in a square of half-side `size` around `center`: its shade over its beam.
fn spot(center: Pos2, size: f32) -> Vec<Shape> {
    let shape = |corners: [(f32, f32); 4], color| {
        let points = corners
            .iter()
            .map(|&(x, y)| center + vec2(x, y) * size)
            .collect();
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    vec![
        shape(BEAM, LIGHT_COLOR.gamma_multiply(BEAM_OPACITY)),
        shape(SHADE, BULB_BASE_COLOR),
    ]
}

/// An area light's glyph in a square of half-side `size` around `center`: its panel, its rays under it.
fn area(center: Pos2, size: f32) -> Vec<Shape> {
    let [top_left, bottom_right] = PANEL.map(|(x, y)| center + vec2(x, y) * size);
    let panel = Shape::rect_filled(Rect::from_min_max(top_left, bottom_right), 0.0, LIGHT_COLOR);
    let (start, end) = PANEL_RAY_SPAN;
    let rays = PANEL_RAYS.iter().map(|&x| {
        Shape::line_segment(
            [center + vec2(x, start) * size, center + vec2(x, end) * size],
            Stroke::new(LINE_WIDTH, LIGHT_COLOR),
        )
    });
    [panel].into_iter().chain(rays).collect()
}

/// A volume's glyph in a square of half-side `size` around `center`: banks of mist.
fn mist(center: Pos2, size: f32) -> Vec<Shape> {
    MIST_BANKS
        .iter()
        .map(|&(y, start, end)| {
            Shape::line_segment(
                [center + vec2(start, y) * size, center + vec2(end, y) * size],
                Stroke::new(LINE_WIDTH, VOLUME_COLOR),
            )
        })
        .collect()
}

/// A decal's glyph in a square of half-side `size` around `center`: a splash and its drops.
fn splash(center: Pos2, size: f32) -> Vec<Shape> {
    let drops = SPLASH_DROPS.iter().map(|&(x, y, radius)| {
        Shape::circle_filled(center + vec2(x, y) * size, radius * size, DECAL_COLOR)
    });
    [Shape::circle_filled(
        center,
        SPLASH_RADIUS * size,
        DECAL_COLOR,
    )]
    .into_iter()
    .chain(drops)
    .collect()
}

/// The half of the disc of `radius` around `center` above it (`side` -1) or below it (`side` 1), filled with
/// `color`.
fn half_disc(center: Pos2, radius: f32, (color, side): (Color32, f32)) -> Shape {
    let points = (0..=ARC_SEGMENTS)
        .map(|segment| {
            let angle = f32::from(segment) * TAU / 2.0 / f32::from(ARC_SEGMENTS);
            center + vec2(angle.cos(), side * angle.sin()) * radius
        })
        .collect();
    Shape::convex_polygon(points, color, Stroke::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::ALL_ICONS;

    #[test]
    fn every_glyph_stays_within_its_square() {
        let (center, size) = (Pos2::new(40.0, 30.0), 8.0);
        let square = Rect::from_center_size(center, vec2(2.0, 2.0) * size).expand(LINE_WIDTH);
        for icon in ALL_ICONS {
            let shapes = glyph(icon, center, size);
            assert!(!shapes.is_empty(), "{icon:?}");
            for shape in shapes {
                assert!(
                    square.contains_rect(shape.visual_bounding_rect()),
                    "{icon:?}"
                );
            }
        }
    }
}
