//! The packed sprite's description: where each frame lies in the pages, and its anchor, written as RON.

use fresnel_assets::{PackSettings, PackedAnimation, PackedFrame, PackedSprite};
use ron::ser::PrettyConfig;

use super::Frame;
use super::layout::Layout;
use crate::sprite::RenderedSprite;

/// First line of the description file. It names no date or machine, and no path but the model's from the game's
/// root: the same frames give the same bytes.
const HEADER: &str = "// Packed into atlases by `fresnel_tools pack` (docs/asset-pipeline.md).\n";
/// Nesting depth down to which the RON text spreads over lines, deeper values staying on one: each frame on a
/// line of its own, as `PackedSprite(animations: [PackedAnimation(frames: [[PackedFrame(…)]])])` nests a frame's
/// values sixth.
const LINES_DEPTH: usize = 5;

/// The description of `rendered` packed as `layout` says: `frames` are the rendered sprite's, in the order of
/// [`RenderedSprite::frames`], with their coverage; `shadow_mesh` says whether its shadow mesh is carried with it;
/// its pack `settings`, whether decals land on it (its model's default if they do not say) and whether, a decal, it
/// flattens what it lies on.
pub(super) fn describe(
    rendered: &RenderedSprite,
    (frames, layout): (&[Frame<'_>], &Layout),
    shadow_mesh: bool,
    settings: &PackSettings,
) -> PackedSprite {
    let (anchor_x, anchor_y) = rendered.packed_anchor_px();
    let mut packed = frames
        .iter()
        .zip(&layout.placements)
        .map(|(frame, placement)| match (frame.bounds, placement) {
            (Some(bounds), Some(placement)) => PackedFrame {
                page: placement.page,
                position_px: (placement.x, placement.y),
                size_px: (bounds.width, bounds.height),
                anchor_px: (offset(anchor_x, bounds.x), offset(anchor_y, bounds.y)),
            },
            _ => PackedFrame {
                page: 0,
                position_px: (0, 0),
                size_px: (0, 0),
                anchor_px: (0, 0),
            },
        });
    let animations = rendered
        .animations
        .iter()
        .map(|animation| PackedAnimation {
            name: animation.name.clone(),
            frames_per_second: animation.frames_per_second,
            frames: (0..rendered.directions)
                .map(|_| packed.by_ref().take(animation.frames as usize).collect())
                .collect(),
        })
        .collect();
    PackedSprite {
        page_sizes_px: layout.page_sizes_px.clone(),
        depth_range_m: rendered.depth_range_m,
        directions: rendered.directions,
        animations,
        shadow_mesh,
        model: rendered.model.clone(),
        // A decal's texture takes none; a sprite records its model's default, which the engine then needs not guess.
        decals: (!rendered.decal).then(|| settings.decals.unwrap_or_else(|| rendered.is_static())),
        decal: rendered.decal,
        flattens: rendered.decal && settings.flattens,
    }
}

/// `to` from `from`, in pixels: negative when `to` lies before.
fn offset(to: u32, from: u32) -> i32 {
    let to = i32::try_from(to).expect("rendered frames are far smaller than 2³¹ pixels");
    let from = i32::try_from(from).expect("rendered frames are far smaller than 2³¹ pixels");
    to - from
}

/// The description file's text: the header, then `sprite` as RON, one frame per line.
pub(super) fn to_text(sprite: &PackedSprite) -> String {
    let config = PrettyConfig::new()
        .struct_names(true)
        .depth_limit(LINES_DEPTH)
        .new_line("\n");
    let body = ron::ser::to_string_pretty(sprite, config)
        .expect("a packed sprite is numbers and names, which RON always writes");
    format!("{HEADER}{body}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Rect;
    use crate::pack::layout::Placement;
    use crate::sprite::RenderedAnimation;

    /// A sprite of 1 animation of 2 frames, from 2 directions, 32 × 32 pixels anchored at (16, 30) once packed,
    /// rendered twice as large.
    fn rendered() -> RenderedSprite {
        RenderedSprite {
            size_px: (64, 64),
            anchor_px: (32, 60),
            supersampling: 2,
            depth_range_m: (-1.0, 1.0),
            directions: 2,
            animations: vec![RenderedAnimation {
                name: "walk".to_owned(),
                frames: 2,
                frames_per_second: 12.0,
            }],
            model: Some("art/hero.blend".to_owned()),
            shadow: fresnel_assets::ShadowCasting::ScreenSpace,
            decal: false,
        }
    }

    #[test]
    fn frames_go_by_direction_with_their_anchor_from_their_corner() {
        let rendered = rendered();
        let ids: Vec<_> = rendered.frames().collect();
        let bounds = [
            Some(Rect {
                x: 10,
                y: 4,
                width: 12,
                height: 26,
            }),
            None,
            Some(Rect {
                x: 18,
                y: 0,
                width: 4,
                height: 8,
            }),
            Some(Rect {
                x: 0,
                y: 0,
                width: 32,
                height: 32,
            }),
        ];
        let frames: Vec<_> = ids
            .iter()
            .zip(bounds)
            .map(|(&id, bounds)| Frame {
                id,
                rendered: None,
                bounds,
            })
            .collect();
        let layout = Layout {
            page_sizes_px: vec![(64, 64)],
            placements: vec![
                Some(Placement {
                    page: 0,
                    x: 36,
                    y: 0,
                }),
                None,
                Some(Placement {
                    page: 0,
                    x: 36,
                    y: 28,
                }),
                Some(Placement {
                    page: 0,
                    x: 0,
                    y: 0,
                }),
            ],
        };
        let packed = describe(
            &rendered,
            (&frames, &layout),
            false,
            &PackSettings::default(),
        );
        let walk = &packed.animations[0];
        assert_eq!(walk.frames.len(), 2);
        assert_eq!(
            walk.frames[0][0],
            PackedFrame {
                page: 0,
                position_px: (36, 0),
                size_px: (12, 26),
                anchor_px: (6, 26)
            }
        );
        assert_eq!(walk.frames[0][1].size_px, (0, 0));
        // The anchor lies to the left of the frame, and below it.
        assert_eq!(walk.frames[1][0].anchor_px, (-2, 30));
        assert_eq!(walk.frames[1][1].anchor_px, (16, 30));
        assert_eq!(packed.page_sizes_px, [(64, 64)]);
        assert_eq!(packed.model.as_deref(), Some("art/hero.blend"));
    }

    #[test]
    fn the_text_has_one_frame_per_line_and_reads_back() {
        let rendered = rendered();
        let frames: Vec<_> = rendered
            .frames()
            .map(|id| Frame {
                id,
                rendered: None,
                bounds: Some(Rect {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 8,
                }),
            })
            .collect();
        let layout = Layout {
            page_sizes_px: vec![(64, 64)],
            placements: vec![
                Some(Placement {
                    page: 0,
                    x: 0,
                    y: 0
                });
                frames.len()
            ],
        };
        let packed = describe(
            &rendered,
            (&frames, &layout),
            false,
            &PackSettings::default(),
        );
        let text = to_text(&packed);
        assert!(text.starts_with(HEADER));
        let frame_lines = text
            .lines()
            .filter(|line| line.trim_start().starts_with("PackedFrame("))
            .count();
        assert_eq!(frame_lines, frames.len(), "{text}");
        let read: PackedSprite = ron::from_str(&text).expect("the text is RON");
        assert_eq!(read, packed);
    }
}
